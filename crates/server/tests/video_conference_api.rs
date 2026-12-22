//! Video calls, part 2 (docs/superpowers/specs/2026-12-13-video-calls-design.md,
//! «Доповнення 14.12.2026»): a staff member calls up to five people at once;
//! colleagues call any colleague (owner's decision of 14.12.2026), a patient
//! only under the chat's rules for every staff member in the call; a request
//! with one person who may not take part is refused as a whole.

use std::collections::BTreeSet;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::video::lifecycle;
use gmed_server::video::notify;
use gmed_server::video::reconcile;

use crate::support;
use crate::video_calls_api::{
    FakeMailApi, PatientCase, VideoTest, api_request, audit_count, call_api, call_count,
    call_events, call_id_of, call_notices, connected_call, end_state, events_of, join,
    participant_event, participant_state, patient_case, removed_identities, revoke_assignment,
    room_name, seed_patient, seed_patient_assignment, seed_user, send_webhook, sign_in,
    start_fake_mail_api, token_claims, unique_tag, users, video_test, video_test_with_mail,
    view_of, wait_for_events,
};

/// `POST /video-calls` with the new body.
async fn create_with(
    app: &Router,
    bearer: &str,
    user_ids: &[Uuid],
    patient_id: Option<Uuid>,
) -> (StatusCode, Value) {
    let mut body = json!({ "user_ids": user_ids });
    if let Some(patient_id) = patient_id {
        body["patient_id"] = json!(patient_id);
    }
    call_api(app, "POST", "", bearer, Some(body), None).await
}

/// An active colleague of `role` with a live session.
async fn colleague(test: &VideoTest, prefix: &str, role: &str) -> (Uuid, String) {
    let tag = unique_tag(prefix);
    let id = seed_user(&test.pool, &tag, role).await;
    let bearer = sign_in(&test.pool, id, role).await;
    (id, bearer)
}

fn refused_ids(body: &Value) -> Vec<Uuid> {
    body["refused_user_ids"]
        .as_array()
        .unwrap_or_else(|| panic!("refused_user_ids in {body}"))
        .iter()
        .map(|id| Uuid::parse_str(id.as_str().unwrap()).unwrap())
        .collect()
}

fn assert_refused(status: StatusCode, body: &Value, expected: &[Uuid]) {
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "video_call_invitees_not_allowed", "{body}");
    assert_eq!(refused_ids(body), expected, "{body}");
}

fn assert_invalid(status: StatusCode, body: &Value, code: &str) {
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], code, "{body}");
}

/// `video_call.*` realtime events that name `user_id` as a target.
async fn video_events_for(pool: &PgPool, user_id: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM realtime_events
         WHERE event_type LIKE 'video_call.%' AND $1 = ANY(target_user_ids)",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn close_cabinet_keeping(pool: &PgPool, patient: Uuid, closed_by: Uuid, kept: &[Uuid]) {
    sqlx::query("INSERT INTO patient_portal_closures (patient_id, closed_by) VALUES ($1, $2)")
        .bind(patient)
        .bind(closed_by)
        .execute(pool)
        .await
        .unwrap();
    for staff in kept {
        sqlx::query(
            "INSERT INTO patient_portal_closure_exceptions (patient_id, item_kind, item_ref)
             VALUES ($1, 'chat', $2)",
        )
        .bind(patient)
        .bind(staff.to_string())
        .execute(pool)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn the_kind_check_allows_a_group_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let checks: Vec<(String, String)> = sqlx::query_as(
        "SELECT conname::text, pg_get_constraintdef(oid) FROM pg_constraint
         WHERE conrelid = 'video_calls'::regclass AND contype = 'c'
           AND pg_get_constraintdef(oid) ILIKE '%kind%'",
    )
    .fetch_all(&test.pool)
    .await
    .unwrap();
    let kind_check = checks
        .iter()
        .find(|(name, _)| name == "video_calls_kind_check")
        .unwrap_or_else(|| panic!("video_calls_kind_check missing: {checks:?}"));
    for kind in ["'direct'", "'appointment'", "'group'"] {
        assert!(kind_check.1.contains(kind), "{checks:?}");
    }
    assert!(
        checks
            .iter()
            .any(|(name, _)| name == "video_calls_appointment_kind_chk"),
        "expected video_calls_appointment_kind_chk in {checks:?}"
    );
}

#[tokio::test]
async fn a_manager_calls_two_colleagues_and_one_group_call_rings_both() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "conf-ring", "patient_manager").await;
    let (ceo, _) = colleague(&test, "conf-ring", "ceo").await;
    let (concierge, _) = colleague(&test, "conf-ring", "concierge").await;

    let (status, created) = create_with(&test.app, &manager_bearer, &[ceo, concierge], None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["kind"], "group", "{created}");
    assert_eq!(created["patient_id"], Value::Null);
    assert_eq!(created["initiator_user_id"], json!(manager));
    assert_eq!(created["participants"].as_array().unwrap().len(), 3);
    let call_id = call_id_of(&created);
    assert!(call_events(&test.pool, call_id).await.is_empty());

    let (status, joined) = join(&test.app, &manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    wait_for_events(&test.pool, call_id, "video_call.updated", 1).await;
    let events = call_events(&test.pool, call_id).await;
    let ringing = events_of(&events, "video_call.ringing");
    assert_eq!(ringing.len(), 1, "{events:?}");
    assert_eq!(ringing[0].targets, users(&[ceo, concierge]));
    assert_eq!(ringing[0].payload["kind"], "group");
    let invites: Vec<Uuid> = call_notices(&test.pool, call_id)
        .await
        .into_iter()
        .filter(|notice| notice.kind == "video_call_invite")
        .map(|notice| notice.user_id)
        .collect();
    assert_eq!(users(&invites), users(&[ceo, concierge]));
    assert_eq!(invites.len(), 2);
}

#[tokio::test]
async fn one_invitee_still_makes_a_direct_call_that_is_reused() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "conf-one", "patient_manager").await;
    let (ceo, _) = colleague(&test, "conf-one", "ceo").await;

    let (status, first) = create_with(&test.app, &manager_bearer, &[ceo], None).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert_eq!(first["kind"], "direct");
    let (status, again) = create_with(&test.app, &manager_bearer, &[ceo], None).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["id"], first["id"]);
    let (status, legacy) = call_api(
        &test.app,
        "POST",
        "",
        &manager_bearer,
        Some(json!({ "peer_user_id": ceo, "patient_id": null })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{legacy}");
    assert_eq!(legacy["id"], first["id"]);
    assert_eq!(call_count(&test.pool, ceo).await, 1);
}

#[tokio::test]
async fn a_conference_is_never_reused() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "conf-new", "patient_manager").await;
    let (ceo, _) = colleague(&test, "conf-new", "ceo").await;
    let (billing, _) = colleague(&test, "conf-new", "billing").await;

    let (status, first) = create_with(&test.app, &manager_bearer, &[ceo, billing], None).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let (status, second) = create_with(&test.app, &manager_bearer, &[ceo, billing], None).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    assert_ne!(first["id"], second["id"]);
    assert_eq!(second["kind"], "group");
}

#[tokio::test]
async fn the_whole_request_is_refused_when_one_invitee_is_not_allowed() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "conf-refused").await;
    let (other_manager, other_bearer) = colleague(&test, "conf-refused", "patient_manager").await;
    let (ceo, _) = colleague(&test, "conf-refused", "ceo").await;

    // The other manager shares no patient with the portal login.
    let (status, refused) = create_with(&test.app, &other_bearer, &[ceo, case.portal], None).await;
    assert_refused(status, &refused, &[case.portal]);
    for person in [other_manager, ceo, case.portal] {
        assert_eq!(call_count(&test.pool, person).await, 0);
        assert_eq!(video_events_for(&test.pool, person).await, 0);
    }
    let notices: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_notifications WHERE entity_type = 'video_call'
         AND user_id = ANY($1)",
    )
    .bind(vec![other_manager, ceo, case.portal])
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(notices, 0);
    let (status, active) =
        call_api(&test.app, "GET", "/active", &case.portal_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["calls"], json!([]));
}

#[tokio::test]
async fn staff_who_may_not_talk_with_the_patient_refuse_the_request() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "conf-billing").await;
    let (billing, _) = colleague(&test, "conf-billing", "billing").await;
    // Billing never chats with a patient, even when assigned.
    seed_patient_assignment(&test.pool, case.patient, billing, test.admin_id).await;
    let (interpreter, _) = colleague(&test, "conf-billing", "interpreter").await;
    seed_patient_assignment(&test.pool, case.patient, interpreter, test.admin_id).await;

    let (status, refused) = create_with(
        &test.app,
        &case.manager_bearer,
        &[case.portal, billing],
        None,
    )
    .await;
    assert_refused(status, &refused, &[billing]);
    assert_eq!(call_count(&test.pool, case.portal).await, 0);

    let (status, created) = create_with(
        &test.app,
        &case.manager_bearer,
        &[case.portal, interpreter],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["kind"], "group");
    assert_eq!(created["patient_id"], json!(case.patient));
}

#[tokio::test]
async fn it_admin_may_call_an_interpreter_in_a_conference() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, it_bearer) = colleague(&test, "conf-it", "it_admin").await;
    let (ceo, _) = colleague(&test, "conf-it", "ceo").await;
    let (interpreter, _) = colleague(&test, "conf-it", "interpreter").await;

    let (status, created) = create_with(&test.app, &it_bearer, &[ceo, interpreter], None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["kind"], "group");
}

#[tokio::test]
async fn a_one_to_one_call_from_the_menu_between_staff_who_cannot_chat() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, it_bearer) = colleague(&test, "conf-it-one", "it_admin").await;
    let (interpreter, interpreter_bearer) = colleague(&test, "conf-it-one", "interpreter").await;

    let (status, created) = create_with(&test.app, &it_bearer, &[interpreter], None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["kind"], "direct");
    let call_id = call_id_of(&created);
    let (status, joined) = join(&test.app, &interpreter_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    assert_eq!(
        token_claims(joined["token"].as_str().unwrap())["sub"],
        json!(interpreter.to_string())
    );

    // The chat itself keeps its role pairs.
    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/messages/{interpreter}"))
        .header("Authorization", &it_bearer)
        .header("Content-Type", "application/json")
        .body(Body::from(
            serde_json::to_vec(&json!({ "message": "synthetic test message" })).unwrap(),
        ))
        .unwrap();
    let response = test.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn it_admin_cannot_call_with_a_patient() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "conf-it-patient").await;
    let (it_admin, it_bearer) = colleague(&test, "conf-it-patient", "it_admin").await;
    seed_patient_assignment(&test.pool, case.patient, it_admin, test.admin_id).await;

    let (status, refused) =
        create_with(&test.app, &it_bearer, &[case.manager, case.portal], None).await;
    assert_refused(status, &refused, &[case.portal]);
    let (status, refused) = create_with(
        &test.app,
        &case.manager_bearer,
        &[case.portal, it_admin],
        None,
    )
    .await;
    assert_refused(status, &refused, &[it_admin]);
    assert_eq!(call_count(&test.pool, case.portal).await, 0);
}

#[tokio::test]
async fn an_inactive_colleague_is_refused() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "conf-inactive", "patient_manager").await;
    let (ceo, _) = colleague(&test, "conf-inactive", "ceo").await;
    let (gone, _) = colleague(&test, "conf-inactive", "concierge").await;
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(gone)
        .execute(&test.pool)
        .await
        .unwrap();

    let (status, refused) = create_with(&test.app, &manager_bearer, &[ceo, gone], None).await;
    assert_refused(status, &refused, &[gone]);
    assert_eq!(call_count(&test.pool, ceo).await, 0);
}

#[tokio::test]
async fn a_closed_cabinet_refuses_staff_not_kept_in_the_chat() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "conf-closed").await;
    let (interpreter, interpreter_bearer) = colleague(&test, "conf-closed", "interpreter").await;
    seed_patient_assignment(&test.pool, case.patient, interpreter, test.admin_id).await;
    close_cabinet_keeping(&test.pool, case.patient, test.admin_id, &[case.manager]).await;

    let (status, refused) = create_with(
        &test.app,
        &case.manager_bearer,
        &[case.portal, interpreter],
        None,
    )
    .await;
    assert_refused(status, &refused, &[interpreter]);
    let (status, refused) = create_with(&test.app, &interpreter_bearer, &[case.portal], None).await;
    assert_refused(status, &refused, &[case.portal]);
    assert_eq!(call_count(&test.pool, case.portal).await, 0);

    // The kept manager still calls the patient.
    let (status, created) =
        create_with(&test.app, &case.manager_bearer, &[case.portal], None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
}

#[tokio::test]
async fn an_unknown_invitee_is_listed_not_404() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "conf-unknown", "patient_manager").await;
    let (ceo, _) = colleague(&test, "conf-unknown", "ceo").await;
    let unknown = Uuid::new_v4();

    let (status, refused) = create_with(&test.app, &manager_bearer, &[ceo, unknown], None).await;
    assert_refused(status, &refused, &[unknown]);
    // One unknown person alone gets the same answer.
    let (status, refused) = create_with(&test.app, &manager_bearer, &[unknown], None).await;
    assert_refused(status, &refused, &[unknown]);
    assert_eq!(call_count(&test.pool, ceo).await, 0);
}

#[tokio::test]
async fn six_people_is_the_limit_at_create() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "conf-six", "patient_manager").await;
    let mut invitees = Vec::new();
    for _ in 0..6 {
        invitees.push(colleague(&test, "conf-six", "concierge").await.0);
    }

    let (status, created) = create_with(&test.app, &manager_bearer, &invitees[..5], None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["participants"].as_array().unwrap().len(), 6);
    let (status, refused) = create_with(&test.app, &manager_bearer, &invitees, None).await;
    assert_invalid(status, &refused, "video_call_too_many_people");
    assert_eq!(call_count(&test.pool, invitees[5]).await, 0);
}

#[tokio::test]
async fn invalid_invitee_lists_are_refused() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "conf-invalid", "patient_manager").await;
    let (ceo, _) = colleague(&test, "conf-invalid", "ceo").await;

    for list in [vec![], vec![manager], vec![ceo, ceo], vec![ceo, manager]] {
        let (status, refused) = create_with(&test.app, &manager_bearer, &list, None).await;
        assert_invalid(status, &refused, "video_call_invalid_invitees");
    }
    // No list at all, an unreadable id, and both bodies at once.
    for body in [
        json!({}),
        json!({ "user_ids": ["not-a-uuid"] }),
        json!({ "user_ids": [ceo], "peer_user_id": ceo }),
    ] {
        let (status, refused) =
            call_api(&test.app, "POST", "", &manager_bearer, Some(body), None).await;
        assert_invalid(status, &refused, "video_call_invalid_invitees");
    }
    assert_eq!(call_count(&test.pool, ceo).await, 0);
}

#[tokio::test]
async fn two_portal_logins_are_refused() {
    let Some(test) = video_test().await else {
        return;
    };
    let first = patient_case(&test, "conf-two-a").await;
    let tag = unique_tag("conf-two-b");
    let second_portal = seed_user(&test.pool, &tag, "patient").await;
    let second_patient = seed_patient(&test.pool, test.admin_id, &tag).await;
    seed_patient_assignment(&test.pool, second_patient, second_portal, test.admin_id).await;
    seed_patient_assignment(&test.pool, second_patient, first.manager, test.admin_id).await;

    let (status, refused) = create_with(
        &test.app,
        &first.manager_bearer,
        &[first.portal, second_portal],
        None,
    )
    .await;
    assert_invalid(status, &refused, "video_call_one_patient_only");
    assert_eq!(call_count(&test.pool, first.portal).await, 0);
}

#[tokio::test]
async fn a_parent_of_two_children_needs_the_patient_context_in_a_conference() {
    let Some(test) = video_test().await else {
        return;
    };
    let tag = unique_tag("conf-family");
    let parent = seed_user(&test.pool, &tag, "patient").await;
    let (manager, manager_bearer) = colleague(&test, "conf-family", "patient_manager").await;
    let (interpreter, _) = colleague(&test, "conf-family", "interpreter").await;
    let child_a = seed_patient(&test.pool, test.admin_id, &format!("{tag}-a")).await;
    let child_b = seed_patient(&test.pool, test.admin_id, &format!("{tag}-b")).await;
    for child in [child_a, child_b] {
        seed_patient_assignment(&test.pool, child, parent, test.admin_id).await;
        seed_patient_assignment(&test.pool, child, manager, test.admin_id).await;
    }
    seed_patient_assignment(&test.pool, child_b, interpreter, test.admin_id).await;

    let (status, refused) =
        create_with(&test.app, &manager_bearer, &[parent, interpreter], None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "patient_context_required", "{refused}");

    // The interpreter works on child B only.
    let (status, refused) = create_with(
        &test.app,
        &manager_bearer,
        &[parent, interpreter],
        Some(child_a),
    )
    .await;
    assert_refused(status, &refused, &[interpreter]);

    let (status, created) = create_with(
        &test.app,
        &manager_bearer,
        &[parent, interpreter],
        Some(child_b),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["patient_id"], json!(child_b));
    assert_eq!(created["kind"], "group");
}

#[tokio::test]
async fn every_participant_of_a_conference_gets_a_token() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "conf-tokens").await;
    let (interpreter, interpreter_bearer) = colleague(&test, "conf-tokens", "interpreter").await;
    seed_patient_assignment(&test.pool, case.patient, interpreter, test.admin_id).await;

    let (status, created) = create_with(
        &test.app,
        &case.manager_bearer,
        &[case.portal, interpreter],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);

    let (status, refused) = join(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "video_call_waiting_for_staff");

    let mut rooms = Vec::new();
    for (person, bearer) in [
        (case.manager, &case.manager_bearer),
        (interpreter, &interpreter_bearer),
        (case.portal, &case.portal_bearer),
    ] {
        let (status, joined) = join(&test.app, bearer, call_id).await;
        assert_eq!(status, StatusCode::OK, "{joined}");
        let claims = token_claims(joined["token"].as_str().unwrap());
        assert_eq!(claims["sub"], json!(person.to_string()));
        rooms.push(claims["video"]["room"].clone());
    }
    assert!(rooms[0].is_string());
    assert!(rooms.iter().all(|room| *room == rooms[0]), "{rooms:?}");
}

// ---------------------------------------------------------------------------
// «Добавить участника», decline and close rules (Task 2)
// ---------------------------------------------------------------------------

/// `POST /video-calls/{id}/participants`.
async fn add(
    app: &Router,
    bearer: &str,
    call_id: Uuid,
    user_id: Uuid,
    patient_id: Option<Uuid>,
) -> (StatusCode, Value) {
    let mut body = json!({ "user_id": user_id });
    if let Some(patient_id) = patient_id {
        body["patient_id"] = json!(patient_id);
    }
    let path = format!("/{call_id}/participants");
    call_api(app, "POST", &path, bearer, Some(body), None).await
}

/// `POST /video-calls/{id}/{action}` without a body.
async fn post_action(app: &Router, bearer: &str, call_id: Uuid, action: &str) -> StatusCode {
    let path = format!("/{call_id}/{action}");
    call_api(app, "POST", &path, bearer, None, None).await.0
}

/// A colleague of `role` assigned to the case's patient.
async fn assigned(
    test: &VideoTest,
    case: &PatientCase,
    prefix: &str,
    role: &str,
) -> (Uuid, String) {
    let (id, bearer) = colleague(test, prefix, role).await;
    seed_patient_assignment(&test.pool, case.patient, id, test.admin_id).await;
    (id, bearer)
}

/// A call `bearer` created with `invitees` and joined through the API (the
/// first staff join, which rings); nobody is connected yet.
async fn started_call(test: &VideoTest, bearer: &str, invitees: &[Uuid]) -> Uuid {
    let (status, created) = create_with(&test.app, bearer, invitees, None).await;
    assert!(status.is_success(), "{created}");
    let call_id = call_id_of(&created);
    let (status, joined) = join(&test.app, bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    wait_for_events(&test.pool, call_id, "video_call.updated", 1).await;
    call_id
}

fn session_of(user: Uuid) -> String {
    format!("PA_{}", user.simple())
}

/// `people` connected to the call's room: presence rows as LiveKit's
/// webhook writes them, and LiveKit's participant list agreeing.
async fn connect(test: &VideoTest, call_id: Uuid, people: &[Uuid]) {
    let now = Utc::now();
    let sessions: Vec<String> = people.iter().map(|user| session_of(*user)).collect();
    for (user, session) in people.iter().zip(&sessions) {
        assert!(
            lifecycle::record_join(&test.state, call_id, *user, session, now)
                .await
                .unwrap()
        );
    }
    let listed: Vec<(Uuid, &str)> = people
        .iter()
        .copied()
        .zip(sessions.iter().map(String::as_str))
        .collect();
    let room = room_name(&test.pool, call_id).await;
    test.livekit.set_room(&room, &listed);
}

async fn is_present(pool: &PgPool, call_id: Uuid, user_id: Uuid) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM video_call_presence
                        WHERE call_id = $1 AND user_id = $2 AND left_at IS NULL)",
    )
    .bind(call_id)
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn name_of(pool: &PgPool, user_id: Uuid) -> String {
    sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The users holding a notice of `kind` about the call, one entry per row.
async fn notified(pool: &PgPool, call_id: Uuid, kind: &str) -> Vec<Uuid> {
    call_notices(pool, call_id)
        .await
        .into_iter()
        .filter(|notice| notice.kind == kind)
        .map(|notice| notice.user_id)
        .collect()
}

async fn event_count(pool: &PgPool, call_id: Uuid, event_type: &str) -> usize {
    events_of(&call_events(pool, call_id).await, event_type).len()
}

async fn call_patient(pool: &PgPool, call_id: Uuid) -> Option<Uuid> {
    sqlx::query_scalar("SELECT patient_id FROM video_calls WHERE id = $1")
        .bind(call_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn participant_count(pool: &PgPool, call_id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM video_call_participants WHERE call_id = $1")
        .bind(call_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn invited_by_of(view: &Value, user_id: Uuid) -> Value {
    view["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|participant| participant["user_id"] == json!(user_id))
        .map(|participant| participant["invited_by"].clone())
        .unwrap_or_else(|| panic!("participant {user_id} in {view}"))
}

#[tokio::test]
async fn a_present_staff_member_adds_an_interpreter_and_only_the_interpreter_rings() {
    let fake = FakeMailApi::default();
    let api_url = start_fake_mail_api(fake.clone()).await;
    let Some(test) = video_test_with_mail(Some(api_url)).await else {
        return;
    };
    let case = patient_case(&test, "add-interpreter").await;
    let (interpreter, _) = assigned(&test, &case, "add-interpreter", "interpreter").await;
    let (call_id, _) = connected_call(&test, &case).await;
    support::wait_until("the patient's invitation e-mail", || async {
        fake.received().len() == 1
    })
    .await;
    let portal_notices_before = call_notices(&test.pool, call_id)
        .await
        .iter()
        .filter(|notice| notice.user_id == case.portal)
        .count();
    let ringing_before = event_count(&test.pool, call_id, "video_call.ringing").await;
    let updated_before = event_count(&test.pool, call_id, "video_call.updated").await;

    let (status, view) = add(&test.app, &case.manager_bearer, call_id, interpreter, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["kind"], "group", "{view}");
    assert_eq!(participant_state(&view, interpreter), "invited");
    wait_for_events(
        &test.pool,
        call_id,
        "video_call.updated",
        updated_before + 1,
    )
    .await;

    let events = call_events(&test.pool, call_id).await;
    let ringing = events_of(&events, "video_call.ringing");
    assert_eq!(ringing.len(), ringing_before + 1, "{events:?}");
    assert_eq!(ringing.last().unwrap().targets, users(&[interpreter]));
    let notices = call_notices(&test.pool, call_id).await;
    let invites: Vec<_> = notices
        .iter()
        .filter(|notice| notice.kind == "video_call_invite" && notice.user_id == interpreter)
        .collect();
    assert_eq!(invites.len(), 1, "{notices:?}");
    assert_eq!(invites[0].patient_id, None);
    assert_eq!(
        invites[0].params,
        json!({ "caller_name": name_of(&test.pool, case.manager).await })
    );
    let portal_notices = notices
        .iter()
        .filter(|notice| notice.user_id == case.portal)
        .count();
    assert_eq!(portal_notices, portal_notices_before, "{notices:?}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(fake.received().len(), 1, "no second e-mail");

    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_participant_added").await,
        1
    );
    let context: Value = sqlx::query_scalar(
        "SELECT context FROM audit_log WHERE entity_type = 'video_call' AND entity_id = $1
           AND action = 'video_call_participant_added'",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(
        context,
        json!({ "call_id": call_id, "user_id": interpreter, "patient_id": case.patient })
    );
}

#[tokio::test]
async fn a_direct_call_with_a_third_person_is_no_longer_reused() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "add-reuse").await;
    let (interpreter, _) = assigned(&test, &case, "add-reuse", "interpreter").await;
    let (call_id, _) = connected_call(&test, &case).await;
    let (status, view) = add(&test.app, &case.manager_bearer, call_id, interpreter, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");

    let (status, created) =
        create_with(&test.app, &case.manager_bearer, &[case.portal], None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_ne!(call_id_of(&created), call_id);
    assert_eq!(created["kind"], "direct");
}

#[tokio::test]
async fn only_a_present_staff_member_may_add() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "add-present").await;
    let (interpreter, interpreter_bearer) =
        assigned(&test, &case, "add-present", "interpreter").await;
    let (ceo, _) = colleague(&test, "add-present", "ceo").await;
    let (_, stranger_bearer) = colleague(&test, "add-present", "patient_manager").await;
    let call_id = started_call(&test, &case.manager_bearer, &[case.portal, interpreter]).await;
    connect(&test, call_id, &[case.manager, case.portal]).await;

    let (status, refused) = add(&test.app, &case.portal_bearer, call_id, ceo, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, refused) = add(&test.app, &interpreter_bearer, call_id, ceo, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["code"], "video_call_not_present", "{refused}");
    let (status, refused) = add(&test.app, &stranger_bearer, call_id, ceo, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");
    assert_eq!(call_count(&test.pool, ceo).await, 0);
    assert_eq!(participant_count(&test.pool, call_id).await, 3);
}

#[tokio::test]
async fn adding_a_patient_sets_the_calls_patient_and_checks_every_staff_member() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "add-patient").await;
    let (interpreter, _) = assigned(&test, &case, "add-patient", "interpreter").await;
    let call_id = started_call(&test, &case.manager_bearer, &[interpreter]).await;
    connect(&test, call_id, &[case.manager, interpreter]).await;
    assert_eq!(call_patient(&test.pool, call_id).await, None);

    let (status, view) = add(&test.app, &case.manager_bearer, call_id, case.portal, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["patient_id"], json!(case.patient), "{view}");
    assert_eq!(view["kind"], "group");
    assert_eq!(call_patient(&test.pool, call_id).await, Some(case.patient));

    assert_eq!(
        post_action(&test.app, &case.manager_bearer, call_id, "end").await,
        StatusCode::NO_CONTENT
    );
    for role in ["billing", "it_admin"] {
        let (other, _) = assigned(&test, &case, "add-patient", role).await;
        let call_id = started_call(&test, &case.manager_bearer, &[other]).await;
        connect(&test, call_id, &[case.manager, other]).await;
        let (status, refused) =
            add(&test.app, &case.manager_bearer, call_id, case.portal, None).await;
        assert_refused(status, &refused, &[other]);
        assert_eq!(call_patient(&test.pool, call_id).await, None, "{role}");
        assert_eq!(participant_count(&test.pool, call_id).await, 2, "{role}");
        assert_eq!(
            audit_count(&test.pool, call_id, "video_call_participant_added").await,
            0
        );
        assert_eq!(
            post_action(&test.app, &case.manager_bearer, call_id, "end").await,
            StatusCode::NO_CONTENT
        );
    }
}

#[tokio::test]
async fn staff_who_may_not_talk_with_patients_cannot_be_added_to_a_patient_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "add-no-patient-chat").await;
    let (call_id, _) = connected_call(&test, &case).await;
    for role in ["billing", "it_admin"] {
        let (other, _) = assigned(&test, &case, "add-no-patient-chat", role).await;
        let (status, refused) = add(&test.app, &case.manager_bearer, call_id, other, None).await;
        assert_refused(status, &refused, &[other]);
        assert_eq!(call_count(&test.pool, other).await, 0, "{role}");
    }
    // The CEO has patient chat, through an assignment like every role.
    let (ceo, _) = assigned(&test, &case, "add-no-patient-chat", "ceo").await;
    let (status, view) = add(&test.app, &case.manager_bearer, call_id, ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
}

#[tokio::test]
async fn a_concierge_joins_a_patient_call_only_for_a_patient_he_works_for() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "add-concierge").await;
    let (call_id, _) = connected_call(&test, &case).await;
    // The patient's portal order is paused: no curator, no task, no active
    // order makes the concierge a stranger to the patient.
    let set_orders = |status: &'static str| {
        sqlx::query("UPDATE orders SET status = $2 WHERE patient_id = $1")
            .bind(case.patient)
            .bind(status)
            .execute(&test.pool)
    };
    set_orders("paused").await.unwrap();
    let (concierge, concierge_bearer) = colleague(&test, "add-concierge", "concierge").await;
    let (status, refused) = add(&test.app, &case.manager_bearer, call_id, concierge, None).await;
    assert_refused(status, &refused, &[concierge]);
    assert_eq!(call_count(&test.pool, concierge).await, 0);

    set_orders("active").await.unwrap();
    let (status, view) = add(&test.app, &case.manager_bearer, call_id, concierge, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let (status, joined) = join(&test.app, &concierge_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");

    // He sits in calls others hold; the chat, and with it a call of his own
    // to the patient, stays with the curators.
    let (_, other_bearer) = colleague(&test, "add-concierge-own", "concierge").await;
    let (status, own) = create_with(&test.app, &other_bearer, &[case.portal], None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "own call: {own}");
}

#[tokio::test]
async fn any_colleague_may_be_added_to_a_staff_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let (it_admin, it_bearer) = colleague(&test, "add-colleague", "it_admin").await;
    let (ceo, _) = colleague(&test, "add-colleague", "ceo").await;
    let (interpreter, _) = colleague(&test, "add-colleague", "interpreter").await;
    let call_id = started_call(&test, &it_bearer, &[ceo]).await;
    connect(&test, call_id, &[it_admin, ceo]).await;

    let (status, view) = add(&test.app, &it_bearer, call_id, interpreter, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["kind"], "group");
}

#[tokio::test]
async fn the_seventh_person_cannot_be_added() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "add-seventh", "patient_manager").await;
    let mut invitees = Vec::new();
    for _ in 0..5 {
        invitees.push(colleague(&test, "add-seventh", "concierge").await);
    }
    let ids: Vec<Uuid> = invitees.iter().map(|(id, _)| *id).collect();
    let call_id = started_call(&test, &manager_bearer, &ids).await;
    connect(&test, call_id, &[manager]).await;
    let (seventh, _) = colleague(&test, "add-seventh", "concierge").await;

    let (status, refused) = add(&test.app, &manager_bearer, call_id, seventh, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "video_call_full", "{refused}");
    assert_eq!(call_count(&test.pool, seventh).await, 0);

    let decliner = &invitees[0].1;
    assert_eq!(
        post_action(&test.app, decliner, call_id, "decline").await,
        StatusCode::NO_CONTENT
    );
    let (status, view) = add(&test.app, &manager_bearer, call_id, seventh, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["participants"].as_array().unwrap().len(), 7);
}

#[tokio::test]
async fn an_existing_participant_cannot_be_added_again() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "add-again").await;
    let (call_id, _) = connected_call(&test, &case).await;
    for person in [case.portal, case.manager] {
        let (status, refused) = add(&test.app, &case.manager_bearer, call_id, person, None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{refused}");
        assert_eq!(refused["code"], "video_call_already_invited", "{refused}");
    }
    assert_eq!(participant_count(&test.pool, call_id).await, 2);
}

#[tokio::test]
async fn adding_to_an_ended_call_is_refused() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "add-ended").await;
    let (interpreter, _) = assigned(&test, &case, "add-ended", "interpreter").await;
    let (call_id, _) = connected_call(&test, &case).await;
    assert_eq!(
        post_action(&test.app, &case.manager_bearer, call_id, "end").await,
        StatusCode::NO_CONTENT
    );
    let (status, refused) = add(&test.app, &case.manager_bearer, call_id, interpreter, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "video_call_ended", "{refused}");
    assert_eq!(call_count(&test.pool, interpreter).await, 0);
}

#[tokio::test]
async fn add_and_end_at_once_leave_no_invitation_for_an_ended_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "add-race").await;
    let (interpreter, _) = assigned(&test, &case, "add-race", "interpreter").await;
    let (call_id, _) = connected_call(&test, &case).await;
    let updated_before = event_count(&test.pool, call_id, "video_call.updated").await;

    let end_path = format!("/{call_id}/end");
    let ((add_status, add_body), (end_status, _)) = tokio::join!(
        add(&test.app, &case.manager_bearer, call_id, interpreter, None),
        call_api(
            &test.app,
            "POST",
            &end_path,
            &case.manager_bearer,
            None,
            None
        ),
    );
    assert_eq!(end_status, StatusCode::NO_CONTENT);
    match add_status {
        StatusCode::OK => {
            // The detached ring of the add has run.
            wait_for_events(
                &test.pool,
                call_id,
                "video_call.updated",
                updated_before + 1,
            )
            .await;
        }
        StatusCode::CONFLICT => assert_eq!(add_body["code"], "video_call_ended", "{add_body}"),
        other => panic!("add answered {other}: {add_body}"),
    }
    assert!(end_state(&test.pool, call_id).await.0);
    let invites: Vec<Uuid> = notified(&test.pool, call_id, "video_call_invite").await;
    assert!(!invites.contains(&interpreter), "{invites:?}");
}

#[tokio::test]
async fn one_decline_in_a_conference_keeps_the_call_open() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "decline-one", "patient_manager").await;
    let (ceo, ceo_bearer) = colleague(&test, "decline-one", "ceo").await;
    let (concierge, _) = colleague(&test, "decline-one", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    assert_eq!(
        users(&notified(&test.pool, call_id, "video_call_invite").await),
        users(&[ceo, concierge])
    );

    assert_eq!(
        post_action(&test.app, &ceo_bearer, call_id, "decline").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    let view = view_of(&test.app, &manager_bearer, call_id).await;
    assert_eq!(participant_state(&view, ceo), "declined");
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_declined").await,
        1
    );
    assert_eq!(
        notified(&test.pool, call_id, "video_call_invite").await,
        vec![concierge]
    );
}

#[tokio::test]
async fn the_view_names_who_invited_each_person() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "add-invited-by").await;
    let (first, first_bearer) = assigned(&test, &case, "add-invited-by", "interpreter").await;
    let (second, _) = assigned(&test, &case, "add-invited-by", "interpreter").await;
    let call_id = started_call(&test, &case.manager_bearer, &[case.portal, first]).await;
    connect(&test, call_id, &[case.manager, first]).await;

    let (status, view) = add(&test.app, &first_bearer, call_id, second, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(invited_by_of(&view, second), json!(first), "{view}");
    assert_eq!(invited_by_of(&view, case.portal), json!(case.manager));
    assert_eq!(invited_by_of(&view, first), json!(case.manager));
    let view = view_of(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(invited_by_of(&view, second), json!(first), "{view}");
}

fn invited_at_of(view: &Value, user_id: Uuid) -> chrono::DateTime<Utc> {
    let participant = view["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|participant| participant["user_id"] == json!(user_id))
        .unwrap_or_else(|| panic!("participant {user_id} in {view}"));
    let raw = participant["invited_at"]
        .as_str()
        .unwrap_or_else(|| panic!("invited_at of {user_id} in {view}"));
    chrono::DateTime::parse_from_rfc3339(raw)
        .unwrap_or_else(|error| panic!("{raw}: {error}"))
        .with_timezone(&Utc)
}

#[tokio::test]
async fn the_view_gives_each_persons_invitation_time() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "invited-at", "patient_manager").await;
    let (ceo, ceo_bearer) = colleague(&test, "invited-at", "ceo").await;
    let (concierge, _) = colleague(&test, "invited-at", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo]).await;
    connect(&test, call_id, &[manager]).await;
    let created: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT created_at FROM video_calls WHERE id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    // The people of the create were invited with it.
    sqlx::query("UPDATE video_call_participants SET invited_at = $2 WHERE call_id = $1")
        .bind(call_id)
        .bind(created)
        .execute(&test.pool)
        .await
        .unwrap();

    let (status, view) = add(&test.app, &manager_bearer, call_id, concierge, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(invited_at_of(&view, manager), created, "{view}");
    assert_eq!(invited_at_of(&view, ceo), created, "{view}");
    assert!(invited_at_of(&view, concierge) > created, "{view}");
    // Every reader gets the same times.
    let view = view_of(&test.app, &ceo_bearer, call_id).await;
    assert!(invited_at_of(&view, concierge) > created, "{view}");
}

// ---------------------------------------------------------------------------
// «Позвонить ещё раз» (additions of 14.12.2026)
// ---------------------------------------------------------------------------

/// `POST /video-calls/{id}/participants/{user_id}/ring`.
async fn ring(app: &Router, bearer: &str, call_id: Uuid, user_id: Uuid) -> (StatusCode, Value) {
    let path = format!("/{call_id}/participants/{user_id}/ring");
    call_api(app, "POST", &path, bearer, None, None).await
}

/// Moves `user_id`'s last invitation (and the call's first staff join if
/// newer) `seconds` into the past, so the 30 s re-ring cooldown has elapsed.
async fn invited_ago(pool: &PgPool, call_id: Uuid, user_id: Uuid, seconds: i64) {
    sqlx::query(
        "UPDATE video_call_participants SET invited_at = now() - make_interval(secs => $3)
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(user_id)
    .bind(seconds as f64)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE video_calls
         SET staff_joined_at = LEAST(staff_joined_at, now() - make_interval(secs => $2))
         WHERE id = $1 AND staff_joined_at IS NOT NULL",
    )
    .bind(call_id)
    .bind(seconds as f64)
    .execute(pool)
    .await
    .unwrap();
}

fn assert_code(status: StatusCode, body: &Value, expected: StatusCode, code: &str) {
    assert_eq!(status, expected, "{body}");
    assert_eq!(body["code"], code, "{body}");
}

#[tokio::test]
async fn a_declined_colleague_is_rung_again_and_answers() {
    let fake = FakeMailApi::default();
    let api_url = start_fake_mail_api(fake.clone()).await;
    let Some(test) = video_test_with_mail(Some(api_url)).await else {
        return;
    };
    let case = patient_case(&test, "ring-again").await;
    let (interpreter, interpreter_bearer) =
        assigned(&test, &case, "ring-again", "interpreter").await;
    let call_id = started_call(&test, &case.manager_bearer, &[case.portal, interpreter]).await;
    connect(&test, call_id, &[case.manager]).await;
    support::wait_until("the patient's invitation e-mail", || async {
        fake.received().len() == 1
    })
    .await;
    let updated_before_decline = event_count(&test.pool, call_id, "video_call.updated").await;
    assert_eq!(
        post_action(&test.app, &interpreter_bearer, call_id, "decline").await,
        StatusCode::NO_CONTENT
    );
    // `decline_call` emits `video_call.updated` in a detached task; wait for it
    // before sampling `updated_before` so the next wait cannot be satisfied by
    // the decline event racing ahead of `ring_again`.
    wait_for_events(
        &test.pool,
        call_id,
        "video_call.updated",
        updated_before_decline + 1,
    )
    .await;
    assert!(
        !notified(&test.pool, call_id, "video_call_invite")
            .await
            .contains(&interpreter)
    );
    invited_ago(&test.pool, call_id, interpreter, 60).await;
    // The invitation uses PostgreSQL now(). Compare timestamps from the same
    // clock even when the database runs in a VM with a different wall clock.
    let before: chrono::DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&test.pool)
        .await
        .unwrap();
    let ringing_before = event_count(&test.pool, call_id, "video_call.ringing").await;
    let updated_before = event_count(&test.pool, call_id, "video_call.updated").await;

    let (status, view) = ring(&test.app, &case.manager_bearer, call_id, interpreter).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(participant_state(&view, interpreter), "invited");
    assert_eq!(invited_by_of(&view, interpreter), json!(case.manager));
    assert!(invited_at_of(&view, interpreter) >= before, "{view}");
    wait_for_events(
        &test.pool,
        call_id,
        "video_call.ringing",
        ringing_before + 1,
    )
    .await;
    wait_for_events(
        &test.pool,
        call_id,
        "video_call.updated",
        updated_before + 1,
    )
    .await;
    let events = call_events(&test.pool, call_id).await;
    let ringing = events_of(&events, "video_call.ringing");
    assert_eq!(ringing.len(), ringing_before + 1, "{events:?}");
    assert_eq!(ringing.last().unwrap().targets, users(&[interpreter]));
    assert_eq!(
        notified(&test.pool, call_id, "video_call_invite")
            .await
            .into_iter()
            .filter(|user| *user == interpreter)
            .count(),
        1
    );
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_participant_rung").await,
        1
    );
    let context: Value = sqlx::query_scalar(
        "SELECT context FROM audit_log WHERE entity_type = 'video_call' AND entity_id = $1
           AND action = 'video_call_participant_rung'",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(
        context,
        json!({ "call_id": call_id, "user_id": interpreter })
    );

    // The interpreter answers this time.
    let (status, joined) = join(&test.app, &interpreter_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");

    // The patient who did not answer is rung again: one notice, still one e-mail per call.
    invited_ago(&test.pool, call_id, case.portal, 60).await;
    let (status, view) = ring(&test.app, &case.manager_bearer, call_id, case.portal).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    // The interpreter's join told everybody too: wait for the ring itself.
    wait_for_events(
        &test.pool,
        call_id,
        "video_call.ringing",
        ringing_before + 2,
    )
    .await;
    support::wait_until("the patient's new invitation notice", || async {
        notified(&test.pool, call_id, "video_call_invite")
            .await
            .contains(&case.portal)
    })
    .await;
    assert_eq!(
        notified(&test.pool, call_id, "video_call_invite")
            .await
            .into_iter()
            .filter(|user| *user == case.portal)
            .count(),
        1
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(fake.received().len(), 1, "no second e-mail");
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_participant_rung").await,
        2
    );
}

#[tokio::test]
async fn ring_again_is_refused_to_whoever_may_not_and_for_whoever_cannot_be_rung() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "ring-refused").await;
    let (interpreter, interpreter_bearer) =
        assigned(&test, &case, "ring-refused", "interpreter").await;
    let (ceo, ceo_bearer) = assigned(&test, &case, "ring-refused", "ceo").await;
    let (outsider, _) = colleague(&test, "ring-refused", "concierge").await;
    let (_, stranger_bearer) = colleague(&test, "ring-refused", "patient_manager").await;
    let call_id = started_call(
        &test,
        &case.manager_bearer,
        &[case.portal, interpreter, ceo],
    )
    .await;
    connect(&test, call_id, &[case.manager, case.portal]).await;
    let manager = &case.manager_bearer;

    // Whoever may not: a patient, staff not in the call, staff outside it.
    let (status, body) = ring(&test.app, &case.portal_bearer, call_id, interpreter).await;
    assert_code(status, &body, StatusCode::FORBIDDEN, "forbidden");
    let (status, body) = ring(&test.app, &ceo_bearer, call_id, interpreter).await;
    assert_code(
        status,
        &body,
        StatusCode::FORBIDDEN,
        "video_call_not_present",
    );
    let (status, _) = ring(&test.app, &stranger_bearer, call_id, interpreter).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Not ringable: in the call, myself, not a participant.
    for target in [case.portal, case.manager, outsider] {
        let (status, body) = ring(&test.app, manager, call_id, target).await;
        assert_code(
            status,
            &body,
            StatusCode::CONFLICT,
            "video_call_not_ringable",
        );
    }
    // Rung less than 30 s ago (the first staff join just rang everybody).
    let (status, body) = ring(&test.app, manager, call_id, interpreter).await;
    assert_code(
        status,
        &body,
        StatusCode::CONFLICT,
        "video_call_rung_recently",
    );
    // Lost the right to the patient: refused by name.
    assert_eq!(
        post_action(&test.app, &interpreter_bearer, call_id, "decline").await,
        StatusCode::NO_CONTENT
    );
    invited_ago(&test.pool, call_id, interpreter, 60).await;
    revoke_assignment(&test.pool, case.patient, interpreter).await;
    let (status, body) = ring(&test.app, manager, call_id, interpreter).await;
    assert_refused(status, &body, &[interpreter]);
    let view = view_of(&test.app, manager, call_id).await;
    assert_eq!(participant_state(&view, interpreter), "declined");

    // A staff member in the room may invite the initiator back after a departure.
    connect(&test, call_id, &[ceo]).await;
    sqlx::query(
        "UPDATE video_call_presence SET left_at = now()
         WHERE call_id = $1 AND user_id = $2 AND left_at IS NULL",
    )
    .bind(call_id)
    .bind(case.manager)
    .execute(&test.pool)
    .await
    .unwrap();
    invited_ago(&test.pool, call_id, case.manager, 60).await;
    let (status, body) = ring(&test.app, &ceo_bearer, call_id, case.manager).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(participant_state(&body, case.manager), "invited");
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_participant_rung").await,
        1
    );
    assert_eq!(
        post_action(&test.app, manager, call_id, "decline").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        participant_state(
            &view_of(&test.app, &ceo_bearer, call_id).await,
            case.manager
        ),
        "declined"
    );

    // An ended call.
    assert_eq!(
        post_action(&test.app, &ceo_bearer, call_id, "end").await,
        StatusCode::NO_CONTENT
    );
    let (status, body) = ring(&test.app, &ceo_bearer, call_id, interpreter).await;
    assert_code(status, &body, StatusCode::CONFLICT, "video_call_ended");
}

#[tokio::test]
async fn a_decliner_is_not_rung_back_into_a_full_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "ring-full", "patient_manager").await;
    let mut invitees = Vec::new();
    for _ in 0..5 {
        invitees.push(colleague(&test, "ring-full", "concierge").await);
    }
    let ids: Vec<Uuid> = invitees.iter().map(|(id, _)| *id).collect();
    let call_id = started_call(&test, &manager_bearer, &ids).await;
    connect(&test, call_id, &[manager]).await;
    let (decliner, decliner_bearer) = invitees[0].clone();
    assert_eq!(
        post_action(&test.app, &decliner_bearer, call_id, "decline").await,
        StatusCode::NO_CONTENT
    );
    let (sixth, _) = colleague(&test, "ring-full", "concierge").await;
    let (status, view) = add(&test.app, &manager_bearer, call_id, sixth, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    invited_ago(&test.pool, call_id, decliner, 60).await;

    let (status, body) = ring(&test.app, &manager_bearer, call_id, decliner).await;
    assert_code(status, &body, StatusCode::CONFLICT, "video_call_full");
    // One who did not answer takes no new place: rung again in a full call.
    invited_ago(&test.pool, call_id, ids[1], 60).await;
    let (status, view) = ring(&test.app, &manager_bearer, call_id, ids[1]).await;
    assert_eq!(status, StatusCode::OK, "{view}");
}

#[tokio::test]
async fn the_last_invitee_declining_closes_the_conference_as_declined() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "decline-all", "patient_manager").await;
    let (ceo, ceo_bearer) = colleague(&test, "decline-all", "ceo").await;
    let (concierge, concierge_bearer) = colleague(&test, "decline-all", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;

    assert_eq!(
        post_action(&test.app, &ceo_bearer, call_id, "decline").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert_eq!(
        post_action(&test.app, &concierge_bearer, call_id, "decline").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("declined".to_string()))
    );
    assert!(
        notified(&test.pool, call_id, "video_call_missed")
            .await
            .is_empty()
    );
    assert!(call_notices(&test.pool, call_id).await.is_empty());
}

#[tokio::test]
async fn the_caller_hanging_up_alone_closes_the_conference_as_missed() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "leave-alone", "patient_manager").await;
    let (ceo, _) = colleague(&test, "leave-alone", "ceo").await;
    let (concierge, _) = colleague(&test, "leave-alone", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    connect(&test, call_id, &[manager]).await;

    assert_eq!(
        post_action(&test.app, &manager_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );
    // The invitees who were rung and never reached: the invitation goes, a
    // missed notice stays, and they are told the call ended.
    assert!(
        notified(&test.pool, call_id, "video_call_invite")
            .await
            .is_empty()
    );
    assert_eq!(
        users(&notified(&test.pool, call_id, "video_call_missed").await),
        users(&[ceo, concierge])
    );
    assert_eq!(
        notified(&test.pool, call_id, "video_call_missed")
            .await
            .len(),
        2
    );
    let events = call_events(&test.pool, call_id).await;
    let ended = events_of(&events, "video_call.ended");
    assert_eq!(ended.len(), 1, "{events:?}");
    assert_eq!(ended[0].targets, users(&[manager, ceo, concierge]));
}

#[tokio::test]
async fn a_conference_goes_on_after_one_person_leaves() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "leave-one", "patient_manager").await;
    let (ceo, ceo_bearer) = colleague(&test, "leave-one", "ceo").await;
    let (concierge, _) = colleague(&test, "leave-one", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    connect(&test, call_id, &[manager, ceo, concierge]).await;

    assert_eq!(
        post_action(&test.app, &ceo_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert!(!is_present(&test.pool, call_id, ceo).await);
    assert!(is_present(&test.pool, call_id, manager).await);
}

#[tokio::test]
async fn the_third_invitee_who_never_answered_gets_a_missed_notice() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "missed-third", "patient_manager").await;
    let (ceo, _) = colleague(&test, "missed-third", "ceo").await;
    let (concierge, _) = colleague(&test, "missed-third", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    connect(&test, call_id, &[manager, ceo]).await;

    assert_eq!(
        post_action(&test.app, &manager_bearer, call_id, "end").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        notified(&test.pool, call_id, "video_call_missed").await,
        vec![concierge]
    );
}

#[tokio::test]
async fn a_closed_cabinet_mid_conference_removes_only_staff_not_kept() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "conf-cabinet").await;
    let (interpreter, _) = assigned(&test, &case, "conf-cabinet", "interpreter").await;
    let call_id = started_call(&test, &case.manager_bearer, &[case.portal, interpreter]).await;
    connect(&test, call_id, &[case.manager, case.portal, interpreter]).await;
    close_cabinet_keeping(&test.pool, case.patient, test.admin_id, &[case.manager]).await;

    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.participants_removed, 1, "{outcome:?}");
    assert_eq!(removed_identities(&test.livekit), users(&[interpreter]));
    assert!(!is_present(&test.pool, call_id, interpreter).await);
    assert!(is_present(&test.pool, call_id, case.manager).await);
    assert!(is_present(&test.pool, call_id, case.portal).await);
    let removals: Vec<Value> = sqlx::query_scalar(
        "SELECT context FROM audit_log WHERE entity_type = 'video_call' AND entity_id = $1
           AND action = 'video_call_participant_removed'",
    )
    .bind(call_id)
    .fetch_all(&test.pool)
    .await
    .unwrap();
    assert_eq!(
        removals,
        vec![json!({ "call_id": call_id, "user_id": interpreter, "reason": "access_lost" })]
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
}

#[tokio::test]
async fn a_participant_who_lost_access_no_longer_reads_the_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "conf-lost").await;
    let (interpreter, interpreter_bearer) =
        assigned(&test, &case, "conf-lost", "interpreter").await;
    let call_id = started_call(&test, &case.manager_bearer, &[case.portal, interpreter]).await;
    let view = view_of(&test.app, &interpreter_bearer, call_id).await;
    assert_eq!(view["id"], json!(call_id));

    revoke_assignment(&test.pool, case.patient, interpreter).await;
    let path = format!("/{call_id}");
    let (status, hidden) = call_api(&test.app, "GET", &path, &interpreter_bearer, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{hidden}");
    let (status, active) =
        call_api(&test.app, "GET", "/active", &interpreter_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["calls"], json!([]), "{active}");

    let view = view_of(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(view["id"], json!(call_id));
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
    assert_eq!(active["calls"].as_array().unwrap().len(), 1, "{active}");

    // Once patient access is revoked, the interpreter may no longer read even the ended call
    // (DSGVO Art. 9 privacy hardening), while the still-assigned manager keeps history access.
    assert_eq!(
        post_action(&test.app, &case.manager_bearer, call_id, "end").await,
        StatusCode::NO_CONTENT
    );
    let (status, hidden) = call_api(&test.app, "GET", &path, &interpreter_bearer, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{hidden}");
    let view = view_of(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(view["state"], "ended");
}

#[tokio::test]
async fn staff_left_closes_a_conference_where_only_the_patient_stayed() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "conf-staff-left").await;
    let (interpreter, _) = assigned(&test, &case, "conf-staff-left", "interpreter").await;
    let call_id = started_call(&test, &case.manager_bearer, &[case.portal, interpreter]).await;
    connect(&test, call_id, &[case.manager, case.portal, interpreter]).await;
    let left_at = Utc::now();
    for staff in [case.manager, interpreter] {
        let session = session_of(staff);
        lifecycle::record_leave(&test.state, call_id, staff, Some(&session), left_at)
            .await
            .unwrap();
    }
    let room = room_name(&test.pool, call_id).await;
    let portal_session = session_of(case.portal);
    test.livekit
        .set_room(&room, &[(case.portal, portal_session.as_str())]);

    let outcome =
        reconcile::reconcile_open_calls(&test.state, left_at + chrono::Duration::seconds(59)).await;
    assert_eq!(outcome.closed_staff_left, 0, "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    let outcome =
        reconcile::reconcile_open_calls(&test.state, left_at + chrono::Duration::seconds(60)).await;
    assert_eq!(outcome.closed_staff_left, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("staff_left".to_string()))
    );
}

// --- From the Task 1 review -------------------------------------------------

#[tokio::test]
async fn a_ring_skips_invitees_who_lost_access() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "ring-recheck").await;
    let (interpreter, _) = assigned(&test, &case, "ring-recheck", "interpreter").await;
    let (status, created) = create_with(
        &test.app,
        &case.manager_bearer,
        &[case.portal, interpreter],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    // Between the create and the first staff join.
    revoke_assignment(&test.pool, case.patient, interpreter).await;
    let (status, joined) = join(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    wait_for_events(&test.pool, call_id, "video_call.updated", 1).await;

    let events = call_events(&test.pool, call_id).await;
    let ringing = events_of(&events, "video_call.ringing");
    assert_eq!(ringing.len(), 1, "{events:?}");
    assert_eq!(ringing[0].targets, users(&[case.portal]));
    assert_eq!(
        notified(&test.pool, call_id, "video_call_invite").await,
        vec![case.portal]
    );

    // The ring of an added person checks again too: a participant row of a
    // person who may not take part gets no ring.
    let (outsider, _) = colleague(&test, "ring-recheck", "interpreter").await;
    sqlx::query(
        "INSERT INTO video_call_participants (call_id, user_id, invited_by) VALUES ($1, $2, $3)",
    )
    .bind(call_id)
    .bind(outsider)
    .bind(case.manager)
    .execute(&test.pool)
    .await
    .unwrap();
    notify::ring_added(&test.state, call_id, case.manager, outsider).await;
    assert_eq!(
        event_count(&test.pool, call_id, "video_call.ringing").await,
        1
    );
    assert_eq!(
        notified(&test.pool, call_id, "video_call_invite").await,
        vec![case.portal]
    );
}

#[tokio::test]
async fn two_portal_logins_are_refused_as_such_only_when_the_caller_may_call_both() {
    let Some(test) = video_test().await else {
        return;
    };
    let first = patient_case(&test, "one-patient-a").await;
    let second = patient_case(&test, "one-patient-b").await;
    let (_, stranger_bearer) = colleague(&test, "one-patient", "patient_manager").await;

    // Neither login is the stranger's to call: nothing tells them what they are.
    let (status, refused) = create_with(
        &test.app,
        &stranger_bearer,
        &[first.portal, second.portal],
        None,
    )
    .await;
    assert_refused(status, &refused, &[first.portal, second.portal]);
    // Only one of them is the first manager's.
    let (status, refused) = create_with(
        &test.app,
        &first.manager_bearer,
        &[first.portal, second.portal],
        None,
    )
    .await;
    assert_refused(status, &refused, &[second.portal]);

    let (call_id, _) = connected_call(&test, &first).await;
    let (status, refused) = add(
        &test.app,
        &first.manager_bearer,
        call_id,
        second.portal,
        None,
    )
    .await;
    assert_refused(status, &refused, &[second.portal]);

    seed_patient_assignment(&test.pool, second.patient, first.manager, test.admin_id).await;
    let (status, refused) = add(
        &test.app,
        &first.manager_bearer,
        call_id,
        second.portal,
        None,
    )
    .await;
    assert_invalid(status, &refused, "video_call_one_patient_only");
    assert_eq!(call_count(&test.pool, second.portal).await, 0);
}

#[tokio::test]
async fn the_ring_names_who_invited_each_person_and_never_rings_the_initiator() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "ring-inviter", "patient_manager").await;
    let (ceo, ceo_bearer) = colleague(&test, "ring-inviter", "ceo").await;
    let (concierge, _) = colleague(&test, "ring-inviter", "concierge").await;
    let (status, created) = create_with(&test.app, &manager_bearer, &[ceo, concierge], None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);

    // An invitee joins before the initiator: theirs is the first staff join.
    let (status, joined) = join(&test.app, &ceo_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    wait_for_events(&test.pool, call_id, "video_call.updated", 1).await;

    let events = call_events(&test.pool, call_id).await;
    let ringing = events_of(&events, "video_call.ringing");
    assert_eq!(ringing.len(), 1, "{events:?}");
    assert_eq!(ringing[0].targets, users(&[concierge]));
    assert!(!ringing[0].targets.contains(&manager));
    let notices = call_notices(&test.pool, call_id).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].user_id, concierge);
    assert_eq!(
        notices[0].params,
        json!({ "caller_name": name_of(&test.pool, manager).await })
    );
    let rung: BTreeSet<Uuid> = notices.iter().map(|notice| notice.user_id).collect();
    assert!(!rung.contains(&manager));
}

// --- Fix round 1 -------------------------------------------------------------

#[tokio::test]
async fn a_leave_by_someone_who_never_entered_keeps_the_conference_open() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "leave-never", "patient_manager").await;
    let (ceo, _) = colleague(&test, "leave-never", "ceo").await;
    let (concierge, concierge_bearer) = colleague(&test, "leave-never", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    // The manager is in the room, but LiveKit has not reported it yet.
    let room = room_name(&test.pool, call_id).await;
    let session = session_of(manager);
    test.livekit.set_room(&room, &[(manager, session.as_str())]);

    assert_eq!(
        post_action(&test.app, &concierge_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert_eq!(
        event_count(&test.pool, call_id, "video_call.ended").await,
        0
    );
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_ended").await,
        0
    );
}

/// The browser disconnects from LiveKit before it posts `/leave`, so the
/// webhook usually closes the last person's presence first (live run of
/// 14.12.2026): the leave of someone who was in the call still closes it.
#[tokio::test]
async fn the_last_person_leaving_closes_the_call_after_livekit_reported_the_leave() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "leave-last", "patient_manager").await;
    let (ceo, ceo_bearer) = colleague(&test, "leave-last", "ceo").await;
    let (concierge, _) = colleague(&test, "leave-last", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    connect(&test, call_id, &[manager, ceo]).await;

    assert_eq!(
        post_action(&test.app, &ceo_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    // LiveKit's `participant_left` for the manager arrives before the POST.
    lifecycle::record_leave(
        &test.state,
        call_id,
        manager,
        Some(&session_of(manager)),
        Utc::now(),
    )
    .await
    .unwrap();
    let room = room_name(&test.pool, call_id).await;
    test.livekit.set_room(&room, &[]);
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    assert_eq!(
        post_action(&test.app, &manager_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("completed".to_string()))
    );
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_ended").await,
        1
    );
}

/// Two people in the call; the CEO's leave was reported by LiveKit, the
/// manager's join was not. Returns the call and its room.
async fn last_one_in_the_database(
    test: &VideoTest,
    prefix: &str,
) -> (Uuid, String, Uuid, Uuid, String) {
    let (manager, manager_bearer) = colleague(test, prefix, "patient_manager").await;
    let (ceo, ceo_bearer) = colleague(test, prefix, "ceo").await;
    let (concierge, _) = colleague(test, prefix, "concierge").await;
    let call_id = started_call(test, &manager_bearer, &[ceo, concierge]).await;
    connect(test, call_id, &[ceo]).await;
    let room = room_name(&test.pool, call_id).await;
    (call_id, room, manager, ceo, ceo_bearer)
}

#[tokio::test]
async fn the_last_leave_closes_at_once_when_livekit_lists_nobody_else() {
    let Some(test) = video_test().await else {
        return;
    };
    let (call_id, room, manager, ceo, ceo_bearer) =
        last_one_in_the_database(&test, "leave-empty").await;
    // The manager's token was never used and has run out.
    sqlx::query(
        "UPDATE video_call_participants SET joining_until = now()
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(manager)
    .execute(&test.pool)
    .await
    .unwrap();
    // LiveKit still lists the leaver (the browser is disconnecting): not somebody else.
    test.livekit
        .set_room(&room, &[(ceo, session_of(ceo).as_str())]);

    assert_eq!(
        post_action(&test.app, &ceo_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );
    let asked = test.livekit.calls("ListParticipants");
    assert_eq!(asked, vec![json!({ "room": room })]);
}

#[tokio::test]
async fn the_last_leave_keeps_the_call_open_while_livekit_lists_another_person() {
    let Some(test) = video_test().await else {
        return;
    };
    let (call_id, room, manager, ceo, ceo_bearer) =
        last_one_in_the_database(&test, "leave-listed").await;
    // The manager is connected, but LiveKit has not reported the join yet.
    let manager_session = session_of(manager);
    test.livekit.set_room(
        &room,
        &[
            (ceo, session_of(ceo).as_str()),
            (manager, manager_session.as_str()),
        ],
    );

    assert_eq!(
        post_action(&test.app, &ceo_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert!(!is_present(&test.pool, call_id, ceo).await);
    // Recorded as the reconciler would.
    assert!(is_present(&test.pool, call_id, manager).await);
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_ended").await,
        0
    );
}

#[tokio::test]
async fn the_last_leave_keeps_the_call_open_when_livekit_cannot_be_asked() {
    let Some(test) = video_test().await else {
        return;
    };
    let (call_id, room, _, ceo, ceo_bearer) = last_one_in_the_database(&test, "leave-broken").await;
    test.livekit.break_room(&room);

    assert_eq!(
        post_action(&test.app, &ceo_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert!(!is_present(&test.pool, call_id, ceo).await);
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_ended").await,
        0
    );
}

#[tokio::test]
async fn cancelling_a_call_that_never_rang_does_not_ask_livekit() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "cancel-no-list", "patient_manager").await;
    let (ceo, _) = colleague(&test, "cancel-no-list", "ceo").await;
    let (status, created) = create_with(&test.app, &manager_bearer, &[ceo], None).await;
    assert!(status.is_success(), "{created}");
    let call_id = call_id_of(&created);

    assert_eq!(
        post_action(&test.app, &manager_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );
    assert!(test.livekit.calls("ListParticipants").is_empty());
}

#[tokio::test]
async fn a_leave_by_someone_who_never_entered_does_not_close_with_a_wrong_reason() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "leave-reason", "patient_manager").await;
    let (ceo, _) = colleague(&test, "leave-reason", "ceo").await;
    let (concierge, concierge_bearer) = colleague(&test, "leave-reason", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    // The CEO was in the room earlier and left; nobody is connected now.
    let session = session_of(ceo);
    let now = Utc::now();
    assert!(
        lifecycle::record_join(&test.state, call_id, ceo, &session, now)
            .await
            .unwrap()
    );
    lifecycle::record_leave(&test.state, call_id, ceo, Some(&session), now)
        .await
        .unwrap();

    assert_eq!(
        post_action(&test.app, &concierge_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_ended").await,
        0
    );
}

#[tokio::test]
async fn a_participant_who_lost_access_cannot_end_the_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "end-lost").await;
    let (interpreter, interpreter_bearer) = assigned(&test, &case, "end-lost", "interpreter").await;
    let call_id = started_call(&test, &case.manager_bearer, &[case.portal, interpreter]).await;
    revoke_assignment(&test.pool, case.patient, interpreter).await;

    let path = format!("/{call_id}/end");
    let (status, refused) =
        call_api(&test.app, "POST", &path, &interpreter_bearer, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    // A staff member who still may stay ends it.
    assert_eq!(
        post_action(&test.app, &case.manager_bearer, call_id, "end").await,
        StatusCode::NO_CONTENT
    );
    assert!(end_state(&test.pool, call_id).await.0);
}

/// Waits until another connection waits for a row lock on the video tables in
/// this database (another suite's lock wait does not count).
async fn wait_for_a_lock_wait(pool: &PgPool) {
    support::wait_until("a connection waiting for a lock", || async {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
                            WHERE datname = current_database() AND wait_event_type = 'Lock'
                              AND query ILIKE '%video_call%')",
        )
        .fetch_one(pool)
        .await
        .unwrap()
    })
    .await;
}

/// A participant row for `user_id`, as an add commits it.
async fn insert_participant(pool: &PgPool, call_id: Uuid, user_id: Uuid, invited_by: Uuid) {
    sqlx::query(
        "INSERT INTO video_call_participants (call_id, user_id, invited_by) VALUES ($1, $2, $3)",
    )
    .bind(call_id)
    .bind(user_id)
    .bind(invited_by)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn a_decline_committed_during_the_ring_leaves_no_invitation() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "ring-declined").await;
    let (interpreter, _) = assigned(&test, &case, "ring-declined", "interpreter").await;
    let (call_id, _) = connected_call(&test, &case).await;
    insert_participant(&test.pool, call_id, interpreter, case.manager).await;
    let ringing_before = event_count(&test.pool, call_id, "video_call.ringing").await;

    // A decline holds the call row (as `decline_call` does) while the ring
    // has already chosen its targets and waits for the row.
    let mut decline = test.pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM video_calls WHERE id = $1 FOR UPDATE")
        .bind(call_id)
        .execute(&mut *decline)
        .await
        .unwrap();
    let state = test.state.clone();
    let manager = case.manager;
    let ring = tokio::spawn(async move {
        notify::ring_added(&state, call_id, manager, interpreter).await;
    });
    wait_for_a_lock_wait(&test.pool).await;
    sqlx::query(
        "UPDATE video_call_participants SET declined_at = now()
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(interpreter)
    .execute(&mut *decline)
    .await
    .unwrap();
    decline.commit().await.unwrap();
    ring.await.unwrap();

    assert!(
        !notified(&test.pool, call_id, "video_call_invite")
            .await
            .contains(&interpreter)
    );
    assert_eq!(
        event_count(&test.pool, call_id, "video_call.ringing").await,
        ringing_before
    );
}

#[tokio::test]
async fn a_ring_after_the_close_writes_no_invitation() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "ring-closed").await;
    let (interpreter, _) = assigned(&test, &case, "ring-closed", "interpreter").await;
    let (call_id, _) = connected_call(&test, &case).await;
    // The add committed, then the call was ended before its ring ran.
    insert_participant(&test.pool, call_id, interpreter, case.manager).await;
    assert_eq!(
        post_action(&test.app, &case.manager_bearer, call_id, "end").await,
        StatusCode::NO_CONTENT
    );
    let ringing_before = event_count(&test.pool, call_id, "video_call.ringing").await;

    notify::ring_added(&test.state, call_id, case.manager, interpreter).await;
    assert!(
        !notified(&test.pool, call_id, "video_call_invite")
            .await
            .contains(&interpreter)
    );
    assert_eq!(
        event_count(&test.pool, call_id, "video_call.ringing").await,
        ringing_before
    );
}

#[tokio::test]
async fn an_added_participant_still_invited_keeps_the_call_open_when_the_others_declined() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "decline-added", "patient_manager").await;
    let (ceo, ceo_bearer) = colleague(&test, "decline-added", "ceo").await;
    let (concierge, concierge_bearer) = colleague(&test, "decline-added", "concierge").await;
    let (interpreter, interpreter_bearer) = colleague(&test, "decline-added", "interpreter").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    connect(&test, call_id, &[manager]).await;
    let (status, view) = add(&test.app, &manager_bearer, call_id, interpreter, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");

    for bearer in [&ceo_bearer, &concierge_bearer] {
        assert_eq!(
            post_action(&test.app, bearer, call_id, "decline").await,
            StatusCode::NO_CONTENT
        );
    }
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert_eq!(
        post_action(&test.app, &interpreter_bearer, call_id, "decline").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("declined".to_string()))
    );
}

#[tokio::test]
async fn adding_a_patient_next_to_unassigned_staff_with_patient_chat_is_refused() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "add-unassigned").await;
    // An interpreter may chat with patients, but not with this one.
    let (interpreter, _) = colleague(&test, "add-unassigned", "interpreter").await;
    let call_id = started_call(&test, &case.manager_bearer, &[interpreter]).await;
    connect(&test, call_id, &[case.manager, interpreter]).await;

    let (status, refused) = add(&test.app, &case.manager_bearer, call_id, case.portal, None).await;
    assert_refused(status, &refused, &[interpreter]);
    assert_eq!(call_patient(&test.pool, call_id).await, None);
    assert_eq!(participant_count(&test.pool, call_id).await, 2);
}

// --- Fix round 2 -------------------------------------------------------------

#[tokio::test]
async fn the_initiator_cancelling_before_anyone_joined_closes_the_call_at_once() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "cancel-early", "patient_manager").await;
    let (ceo, _) = colleague(&test, "cancel-early", "ceo").await;
    let (concierge, concierge_bearer) = colleague(&test, "cancel-early", "concierge").await;
    let (status, created) = create_with(&test.app, &manager_bearer, &[ceo, concierge], None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);

    // An invitee of a call that never rang leaves: nothing changes.
    assert_eq!(
        post_action(&test.app, &concierge_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    // The initiator cancels before anybody joined: closed at once.
    assert_eq!(
        post_action(&test.app, &manager_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_ended").await,
        1
    );
    assert!(call_notices(&test.pool, call_id).await.is_empty());
    assert_eq!(
        event_count(&test.pool, call_id, "video_call.ended").await,
        1
    );
}

// --- Task 3: my recent calls and the people I can call ----------------------

/// `GET /video-calls/recent` of `bearer`, expecting 200.
async fn recent_of(app: &Router, bearer: &str) -> Vec<Value> {
    let (status, body) = call_api(app, "GET", "/recent", bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["calls"].as_array().expect("calls").clone()
}

/// The row of `call_id` in a recent list.
fn recent_row(calls: &[Value], call_id: Uuid) -> &Value {
    calls
        .iter()
        .find(|call| call["id"] == json!(call_id))
        .unwrap_or_else(|| panic!("{call_id} in {calls:?}"))
}

fn ids_of(rows: &[Value], key: &str) -> Vec<Uuid> {
    rows.iter()
        .map(|row| Uuid::parse_str(row[key].as_str().unwrap()).unwrap())
        .collect()
}

/// `GET /video-calls/callable?search=` of `bearer`, expecting 200.
async fn callable_of(app: &Router, bearer: &str, search: &str) -> Vec<Value> {
    let path = format!("/callable?search={search}");
    let (status, body) = call_api(app, "GET", &path, bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["people"].as_array().expect("people").clone()
}

/// A closed call written straight into the tables: `creator` invited
/// `others` at `created_at` and it rang at once; nobody ever connected.
async fn seed_closed_call(
    pool: &PgPool,
    creator: Uuid,
    others: &[Uuid],
    created_at: chrono::DateTime<Utc>,
) -> Uuid {
    let call_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO video_calls
               (room_name, kind, created_by, created_at, staff_joined_at, ended_at, end_reason)
           VALUES ($1, $2, $3, $4, $4, $4 + interval '5 minutes', 'missed')
           RETURNING id"#,
    )
    .bind(lifecycle::new_room_name())
    .bind(if others.len() == 1 { "direct" } else { "group" })
    .bind(creator)
    .bind(created_at)
    .fetch_one(pool)
    .await
    .unwrap();
    let mut people = vec![creator];
    people.extend(others);
    sqlx::query(
        r#"INSERT INTO video_call_participants (call_id, user_id, invited_by, invited_at)
           SELECT $1, person, $2, $3 FROM UNNEST($4::uuid[]) AS person"#,
    )
    .bind(call_id)
    .bind(creator)
    .bind(created_at)
    .bind(&people)
    .execute(pool)
    .await
    .unwrap();
    call_id
}

#[tokio::test]
async fn recent_lists_only_my_calls_newest_first_up_to_30() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "recent-30", "patient_manager").await;
    let (ceo, _) = colleague(&test, "recent-30", "ceo").await;
    let (concierge, _) = colleague(&test, "recent-30", "concierge").await;
    let (interpreter, _) = colleague(&test, "recent-30", "interpreter").await;

    let start = Utc::now() - chrono::Duration::days(1);
    let mut mine = Vec::new();
    for minute in 0..31 {
        let at = start + chrono::Duration::minutes(minute);
        mine.push(seed_closed_call(&test.pool, manager, &[ceo], at).await);
    }
    // The newest call of all is between two others.
    let others = seed_closed_call(
        &test.pool,
        concierge,
        &[interpreter],
        start + chrono::Duration::hours(2),
    )
    .await;

    let calls = recent_of(&test.app, &manager_bearer).await;
    assert_eq!(calls.len(), 30, "{calls:?}");
    let expected: Vec<Uuid> = mine.iter().rev().take(30).copied().collect();
    assert_eq!(ids_of(&calls, "id"), expected);
    assert!(!ids_of(&calls, "id").contains(&mine[0]));
    assert!(!ids_of(&calls, "id").contains(&others));
    let newest = &calls[0];
    assert_eq!(newest["kind"], "direct");
    assert_eq!(newest["outgoing"], true);
    assert_eq!(newest["outcome"], "unanswered");
    assert_eq!(newest["duration_seconds"], Value::Null);
    assert!(newest["ended_at"].is_string(), "{newest}");
    assert_eq!(
        ids_of(newest["people"].as_array().unwrap(), "user_id"),
        vec![ceo]
    );
}

#[tokio::test]
async fn recent_pages_reach_every_call_exactly_once() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, bearer) = colleague(&test, "recent-pages", "patient_manager").await;
    let (ceo, _) = colleague(&test, "recent-pages", "ceo").await;
    let (sales, _) = colleague(&test, "recent-pages", "sales").await;
    let start = Utc::now() - chrono::Duration::days(1);
    let mut expected = Vec::new();
    for index in 0..7 {
        // Two calls of one moment each: the id decides their order.
        let at = start + chrono::Duration::minutes(index / 2);
        expected.push((at, seed_closed_call(&test.pool, manager, &[ceo], at).await));
    }
    // The oldest call is the only one with sales.
    let oldest = start - chrono::Duration::hours(1);
    let rare = seed_closed_call(&test.pool, manager, &[sales], oldest).await;
    expected.push((oldest, rare));
    expected.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let expected: Vec<Uuid> = expected.into_iter().map(|(_, id)| id).collect();

    let mut path = "/recent?limit=3".to_string();
    let mut seen = Vec::new();
    let mut pages = 0;
    loop {
        let (status, body) = call_api(&test.app, "GET", &path, &bearer, None, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        seen.extend(ids_of(body["calls"].as_array().unwrap(), "id"));
        pages += 1;
        if body["next"].is_null() {
            break;
        }
        path = format!(
            "/recent?limit=3&before={}&before_id={}",
            body["next"]["before"].as_str().unwrap(),
            body["next"]["before_id"].as_str().unwrap()
        );
    }
    assert_eq!(pages, 3);
    assert_eq!(seen, expected);

    // A filter fills its page from the older calls too.
    let name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(sales)
        .fetch_one(&test.pool)
        .await
        .unwrap();
    let search = name.replace(' ', "%20");
    let path = format!("/recent?limit=1&search={search}");
    let (status, body) = call_api(&test.app, "GET", &path, &bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids_of(body["calls"].as_array().unwrap(), "id"), vec![rare]);

    let (status, body) = call_api(
        &test.app,
        "GET",
        &format!("/recent?before_id={rare}"),
        &bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn recent_words_each_persons_outcome_from_the_facts() {
    let Some(test) = video_test().await else {
        return;
    };
    let (a, a_bearer) = colleague(&test, "recent-words", "patient_manager").await;
    let (b, b_bearer) = colleague(&test, "recent-words", "ceo").await;
    let (c, c_bearer) = colleague(&test, "recent-words", "concierge").await;
    let (d, d_bearer) = colleague(&test, "recent-words", "interpreter").await;
    let (e, e_bearer) = colleague(&test, "recent-words", "billing").await;

    // A calls B, C and D: A and B talk, C never answers, D declines.
    let conference = started_call(&test, &a_bearer, &[b, c, d]).await;
    assert_eq!(
        post_action(&test.app, &d_bearer, conference, "decline").await,
        StatusCode::NO_CONTENT
    );
    let talk_start = Utc::now() - chrono::Duration::minutes(3);
    for (user, offset) in [(a, 0), (b, 10)] {
        assert!(
            lifecycle::record_join(
                &test.state,
                conference,
                user,
                &session_of(user),
                talk_start + chrono::Duration::seconds(offset),
            )
            .await
            .unwrap()
        );
    }
    lifecycle::record_leave(
        &test.state,
        conference,
        b,
        Some(&session_of(b)),
        talk_start + chrono::Duration::seconds(90),
    )
    .await
    .unwrap();
    assert_eq!(
        post_action(&test.app, &a_bearer, conference, "end").await,
        StatusCode::NO_CONTENT
    );

    // A's second call: nobody answers.
    let lonely = started_call(&test, &a_bearer, &[e]).await;
    assert_eq!(
        post_action(&test.app, &a_bearer, lonely, "end").await,
        StatusCode::NO_CONTENT
    );

    let for_a = recent_of(&test.app, &a_bearer).await;
    assert_eq!(ids_of(&for_a, "id"), vec![lonely, conference]);
    let row = recent_row(&for_a, conference);
    assert_eq!(row["kind"], "group");
    assert_eq!(row["outgoing"], true);
    assert_eq!(row["outcome"], "answered");
    let duration = row["duration_seconds"].as_i64().expect("duration");
    assert!(duration > 0, "{row}");
    assert_eq!(
        users(&ids_of(row["people"].as_array().unwrap(), "user_id")),
        users(&[b, c, d])
    );
    for person in row["people"].as_array().unwrap() {
        assert_eq!(person["is_staff"], true, "{person}");
        assert!(person["name"].is_string() && person["role"].is_string());
        assert!(person.get("email").is_none(), "{person}");
    }
    let row = recent_row(&for_a, lonely);
    assert_eq!(row["outcome"], "unanswered");
    assert_eq!(row["duration_seconds"], Value::Null);
    assert_eq!(row["outgoing"], true);

    let for_b = recent_of(&test.app, &b_bearer).await;
    let row = recent_row(&for_b, conference);
    assert_eq!(row["outcome"], "answered");
    assert_eq!(row["outgoing"], false);
    assert_eq!(row["duration_seconds"].as_i64(), Some(duration));
    assert_eq!(
        users(&ids_of(row["people"].as_array().unwrap(), "user_id")),
        users(&[a, c, d])
    );

    let for_c = recent_of(&test.app, &c_bearer).await;
    assert_eq!(recent_row(&for_c, conference)["outcome"], "missed");
    assert_eq!(
        recent_row(&for_c, conference)["duration_seconds"],
        Value::Null
    );
    let for_d = recent_of(&test.app, &d_bearer).await;
    assert_eq!(recent_row(&for_d, conference)["outcome"], "declined");
    let for_e = recent_of(&test.app, &e_bearer).await;
    assert_eq!(recent_row(&for_e, lonely)["outcome"], "missed");
}

#[tokio::test]
async fn a_call_that_never_rang_is_not_in_the_invitees_list() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "recent-quiet", "patient_manager").await;
    let (ceo, ceo_bearer) = colleague(&test, "recent-quiet", "ceo").await;
    let (status, created) = create_with(&test.app, &manager_bearer, &[ceo], None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let created_at: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT created_at FROM video_calls WHERE id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    reconcile::reconcile_open_calls(
        &test.state,
        created_at + chrono::Duration::minutes(5) + chrono::Duration::seconds(1),
    )
    .await;
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );

    // Closed before it rang: nobody's, not even the creator's.
    assert!(recent_of(&test.app, &ceo_bearer).await.is_empty());
    assert!(recent_of(&test.app, &manager_bearer).await.is_empty());
}

#[tokio::test]
async fn a_start_cancelled_at_the_camera_check_is_not_listed() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "recent-cancel", "patient_manager").await;
    let (ceo, ceo_bearer) = colleague(&test, "recent-cancel", "ceo").await;
    let (status, created) = create_with(&test.app, &manager_bearer, &[ceo], None).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    // Open and mine: listed (as «Идёт») while the camera check is on screen.
    let mine = recent_of(&test.app, &manager_bearer).await;
    assert_eq!(ids_of(&mine, "id"), vec![call_id]);
    assert_eq!(mine[0]["outcome"], "open");
    assert!(recent_of(&test.app, &ceo_bearer).await.is_empty());

    assert_eq!(
        post_action(&test.app, &manager_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert!(end_state(&test.pool, call_id).await.0);
    assert!(recent_of(&test.app, &manager_bearer).await.is_empty());
    assert!(recent_of(&test.app, &ceo_bearer).await.is_empty());
}

#[tokio::test]
async fn a_patient_cannot_read_recent_calls() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "recent-portal").await;
    let (status, body) =
        call_api(&test.app, "GET", "/recent", &case.portal_bearer, None, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn an_erased_patients_calls_leave_the_list() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "recent-erased").await;
    let (ceo, _) = colleague(&test, "recent-erased", "ceo").await;
    let (status, with_patient) =
        create_with(&test.app, &case.manager_bearer, &[case.portal], None).await;
    assert_eq!(status, StatusCode::CREATED, "{with_patient}");
    let with_patient = call_id_of(&with_patient);
    let (status, colleagues) = create_with(&test.app, &case.manager_bearer, &[ceo], None).await;
    assert_eq!(status, StatusCode::CREATED, "{colleagues}");
    let colleagues = call_id_of(&colleagues);
    let before = recent_of(&test.app, &case.manager_bearer).await;
    assert_eq!(
        users(&ids_of(&before, "id")),
        users(&[with_patient, colleagues])
    );
    assert_eq!(recent_row(&before, colleagues)["outcome"], "open");

    let mut tx = test.pool.begin().await.unwrap();
    gmed_server::video::privacy::delete_patient_calls_in_tx(&mut tx, case.patient)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let after = recent_of(&test.app, &case.manager_bearer).await;
    assert_eq!(ids_of(&after, "id"), vec![colleagues]);
}

#[tokio::test]
async fn a_call_record_is_deleted_twelve_months_after_its_end() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "retention").await;
    let (ceo, _) = colleague(&test, "retention", "ceo").await;
    let mut calls = Vec::new();
    // expired, just inside the term, still open
    for close in [true, true, false] {
        let call_id = started_call(&test, &case.manager_bearer, &[ceo]).await;
        if close {
            assert_eq!(
                post_action(&test.app, &case.manager_bearer, call_id, "end").await,
                StatusCode::NO_CONTENT
            );
        }
        calls.push(call_id);
    }
    let now = chrono::Utc::now();
    let months = gmed_server::video::privacy::CALL_RETENTION_MONTHS;
    for (call_id, offset) in [(calls[0], "1 day"), (calls[1], "-1 day")] {
        sqlx::query(
            r#"UPDATE video_calls
               SET created_at = $2 - make_interval(months => $3) - $4::interval - interval '1 hour',
                   ended_at = $2 - make_interval(months => $3) - $4::interval
               WHERE id = $1"#,
        )
        .bind(call_id)
        .bind(now)
        .bind(months)
        .bind(offset)
        .execute(&test.pool)
        .await
        .unwrap();
    }
    let rows_of = |table: &'static str, call_id: Uuid| {
        let pool = test.pool.clone();
        async move {
            let sql = match table {
                "video_call_participants" => {
                    "SELECT count(*) FROM video_call_participants WHERE call_id = $1"
                }
                "video_call_presence" => {
                    "SELECT count(*) FROM video_call_presence WHERE call_id = $1"
                }
                _ => "SELECT count(*) FROM user_notifications WHERE entity_id = $1",
            };
            sqlx::query_scalar::<_, i64>(sql)
                .bind(call_id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert!(rows_of("video_call_participants", calls[0]).await > 0);

    // Other tests share the database: only this test's rows are asserted.
    gmed_server::video::privacy::purge_expired_calls(&test.pool, now)
        .await
        .unwrap();

    let left: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM video_calls WHERE id = ANY($1)")
        .bind(&calls)
        .fetch_all(&test.pool)
        .await
        .unwrap();
    assert_eq!(users(&left), users(&[calls[1], calls[2]]));
    for table in [
        "video_call_participants",
        "video_call_presence",
        "user_notifications",
    ] {
        assert_eq!(rows_of(table, calls[0]).await, 0, "{table}");
    }
    assert!(rows_of("video_call_participants", calls[1]).await > 0);
}

#[tokio::test]
async fn a_participant_who_lost_access_no_longer_sees_the_open_call_in_recent() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "recent-lost").await;
    let (interpreter, interpreter_bearer) =
        assigned(&test, &case, "recent-lost", "interpreter").await;
    let call_id = started_call(&test, &case.manager_bearer, &[case.portal, interpreter]).await;
    let listed = recent_of(&test.app, &interpreter_bearer).await;
    assert_eq!(recent_row(&listed, call_id)["outcome"], "open");

    revoke_assignment(&test.pool, case.patient, interpreter).await;
    let listed = recent_of(&test.app, &interpreter_bearer).await;
    assert!(!ids_of(&listed, "id").contains(&call_id), "{listed:?}");

    // Even after closing, revoked patient access hides the call from the interpreter's
    // recent list (DSGVO Art. 9), while the still-assigned manager keeps it.
    assert_eq!(
        post_action(&test.app, &case.manager_bearer, call_id, "end").await,
        StatusCode::NO_CONTENT
    );
    let listed = recent_of(&test.app, &interpreter_bearer).await;
    assert!(!ids_of(&listed, "id").contains(&call_id), "{listed:?}");
    let manager_listed = recent_of(&test.app, &case.manager_bearer).await;
    assert_eq!(
        recent_row(&manager_listed, call_id)["outcome"],
        "unanswered"
    );
}

#[tokio::test]
async fn callable_lists_every_staff_member_with_the_capability() {
    let Some(test) = video_test().await else {
        return;
    };
    let tag = unique_tag("callable-staff");
    let it_admin = seed_user(&test.pool, &tag, "it_admin").await;
    let it_admin_bearer = sign_in(&test.pool, it_admin, "it_admin").await;
    let interpreter = seed_user(&test.pool, &tag, "interpreter").await;
    let concierge = seed_user(&test.pool, &tag, "concierge").await;
    let ceo = seed_user(&test.pool, &tag, "ceo").await;
    let gone = seed_user(&test.pool, &format!("{tag}-gone"), "interpreter").await;
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(gone)
        .execute(&test.pool)
        .await
        .unwrap();

    let people = callable_of(&test.app, &it_admin_bearer, &tag).await;
    assert_eq!(
        ids_of(&people, "id"),
        vec![ceo, concierge, interpreter],
        "{people:?}"
    );
    for person in &people {
        assert_eq!(person["is_staff"], true, "{person}");
        assert!(person["name"].as_str().unwrap().contains(&tag));
        assert!(person.get("email").is_none(), "{person}");
        assert!(person.get("shared_patients").is_none(), "{person}");
    }
    assert_eq!(people[1]["role"], "concierge");
}

#[tokio::test]
async fn callable_never_lists_patients_the_caller_may_not_call() {
    let Some(test) = video_test().await else {
        return;
    };
    let tag = unique_tag("callable-portal");
    let mine = patient_case(&test, "callable-portal").await;
    let foreign = patient_case(&test, "callable-portal").await;
    for (portal, suffix) in [(mine.portal, "mine"), (foreign.portal, "foreign")] {
        sqlx::query("UPDATE users SET name = $2 WHERE id = $1")
            .bind(portal)
            .bind(format!("Portal {tag} {suffix}"))
            .execute(&test.pool)
            .await
            .unwrap();
    }

    let people = callable_of(&test.app, &mine.manager_bearer, &tag).await;
    assert_eq!(ids_of(&people, "id"), vec![mine.portal], "{people:?}");
    let portal = &people[0];
    assert_eq!(portal["role"], "patient");
    assert_eq!(portal["is_staff"], false);
    assert!(portal.get("email").is_none(), "{portal}");
    let shared = portal["shared_patients"]
        .as_array()
        .expect("shared_patients");
    assert_eq!(ids_of(shared, "id"), vec![mine.patient]);
    assert!(shared[0]["name"].is_string() && shared[0]["patient_id"].is_string());

    // The search is by name only: the login's e-mail finds nobody.
    let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(mine.portal)
        .fetch_one(&test.pool)
        .await
        .unwrap();
    let local_part = email.split('@').next().unwrap();
    assert!(
        callable_of(&test.app, &mine.manager_bearer, local_part)
            .await
            .is_empty()
    );

    // Billing and IT admin never get a portal login, even when assigned.
    for role in ["billing", "it_admin"] {
        let (_, bearer) = assigned(&test, &mine, "callable-portal", role).await;
        let people = callable_of(&test.app, &bearer, &tag).await;
        assert!(people.is_empty(), "{role}: {people:?}");
    }
}

#[tokio::test]
async fn callable_search_filters_by_name() {
    let Some(test) = video_test().await else {
        return;
    };
    let tag = unique_tag("callable-search");
    let (_, manager_bearer) = colleague(&test, "callable-search", "patient_manager").await;
    let alpha = seed_user(&test.pool, &format!("{tag}-alpha"), "ceo").await;
    let beta = seed_user(&test.pool, &format!("{tag}-beta"), "concierge").await;

    let both = callable_of(&test.app, &manager_bearer, &tag).await;
    assert_eq!(ids_of(&both, "id"), vec![alpha, beta]);
    let only = callable_of(&test.app, &manager_bearer, &format!("{tag}-alpha")).await;
    assert_eq!(ids_of(&only, "id"), vec![alpha]);
    // Case-insensitive and trimmed.
    let shouted = format!("%20%20{}-ALPHA%20", tag.to_uppercase());
    let only = callable_of(&test.app, &manager_bearer, &shouted).await;
    assert_eq!(ids_of(&only, "id"), vec![alpha]);
    // A wildcard is a plain character.
    let wildcard = format!("{tag}%25alpha");
    assert!(
        callable_of(&test.app, &manager_bearer, &wildcard)
            .await
            .is_empty()
    );

    // At most 50 rows.
    let many = format!("{tag}-many");
    for index in 0..51 {
        seed_user(&test.pool, &format!("{many}-{index:02}"), "interpreter").await;
    }
    assert_eq!(
        callable_of(&test.app, &manager_bearer, &many).await.len(),
        50
    );
}

#[tokio::test]
async fn a_patient_cannot_read_callable() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "callable-patient").await;
    let (status, body) = call_api(
        &test.app,
        "GET",
        "/callable?search=",
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

// --- Fix round 3: ring-again semantics, callable exclusions/escaping, duration, lead-only ---

/// Creates an active lead with a lead-only portal login via `POST /api/v1/leads`,
/// renames its `users.name` so search tests can target it predictably, and
/// returns `(portal_user_id, live_session_bearer)`.
async fn seed_lead_only_login(
    test: &VideoTest,
    manager_bearer: &str,
    name: &str,
    email: &str,
) -> (Uuid, String) {
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/leads")
        .header("Authorization", manager_bearer)
        .header("Content-Type", "application/json")
        .body(Body::from(
            serde_json::to_vec(&json!({
                "first_name": "Lead",
                "last_name": "Portal",
                "email": email,
            }))
            .unwrap(),
        ))
        .unwrap();
    let response = test.app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let created: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let user_id: Uuid = created["portal_account"]["user_id"]
        .as_str()
        .unwrap_or_else(|| panic!("portal_account.user_id in {created}"))
        .parse()
        .unwrap();
    sqlx::query("UPDATE users SET name = $2 WHERE id = $1")
        .bind(user_id)
        .bind(name)
        .execute(&test.pool)
        .await
        .unwrap();
    let bearer = sign_in(&test.pool, user_id, "patient").await;
    (user_id, bearer)
}

#[tokio::test]
async fn recent_duration_seconds_counts_from_second_persons_first_join_to_last_leave() {
    let Some(test) = video_test().await else {
        return;
    };
    let (a, a_bearer) = colleague(&test, "recent-dur", "patient_manager").await;
    let (b, b_bearer) = colleague(&test, "recent-dur", "ceo").await;

    let t0 = Utc::now() - chrono::Duration::minutes(30);
    let answered_id = seed_closed_call(&test.pool, a, &[b], t0).await;
    sqlx::query("UPDATE video_calls SET end_reason = 'completed' WHERE id = $1")
        .bind(answered_id)
        .execute(&test.pool)
        .await
        .unwrap();
    // 1st person joins at +60s and leaves at +250s; 2nd person's min(joined_at)
    // is +120s (first session) and reconnects until max(left_at) = +265.8s.
    // Talk duration = floor(265.8 - 120.0) = 145s (neither 265s from created_at
    // nor 205s from 1st person's join).
    for (user_id, sid, joined_at, left_at) in [
        (
            a,
            "PA_dur_a1",
            t0 + chrono::Duration::seconds(60),
            t0 + chrono::Duration::seconds(250),
        ),
        (
            b,
            "PA_dur_b1",
            t0 + chrono::Duration::seconds(120),
            t0 + chrono::Duration::seconds(180),
        ),
        (
            b,
            "PA_dur_b2",
            t0 + chrono::Duration::seconds(200),
            t0 + chrono::Duration::seconds(265) + chrono::Duration::milliseconds(800),
        ),
    ] {
        sqlx::query(
            "INSERT INTO video_call_presence (call_id, user_id, session_id, joined_at, left_at)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(answered_id)
        .bind(user_id)
        .bind(sid)
        .bind(joined_at)
        .bind(left_at)
        .execute(&test.pool)
        .await
        .unwrap();
    }

    // Clock-skewed rows where max(left_at) precedes 2nd person's min(joined_at)
    // clamp to 0 rather than returning a negative duration.
    let t1 = t0 + chrono::Duration::minutes(10);
    let clamped_id = seed_closed_call(&test.pool, a, &[b], t1).await;
    sqlx::query("UPDATE video_calls SET end_reason = 'completed' WHERE id = $1")
        .bind(clamped_id)
        .execute(&test.pool)
        .await
        .unwrap();
    for (user_id, sid, joined_at, left_at) in [
        (
            a,
            "PA_clamp_a1",
            t1 + chrono::Duration::seconds(10),
            t1 + chrono::Duration::seconds(20),
        ),
        (
            b,
            "PA_clamp_b1",
            t1 + chrono::Duration::seconds(30),
            t1 + chrono::Duration::seconds(25),
        ),
    ] {
        sqlx::query(
            "INSERT INTO video_call_presence (call_id, user_id, session_id, joined_at, left_at)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(clamped_id)
        .bind(user_id)
        .bind(sid)
        .bind(joined_at)
        .bind(left_at)
        .execute(&test.pool)
        .await
        .unwrap();
    }

    for bearer in [&a_bearer, &b_bearer] {
        let calls = recent_of(&test.app, bearer).await;
        let answered = recent_row(&calls, answered_id);
        assert_eq!(answered["outcome"], "answered", "{answered}");
        assert_eq!(answered["duration_seconds"], json!(145), "{answered}");
        let clamped = recent_row(&calls, clamped_id);
        assert_eq!(clamped["outcome"], "answered", "{clamped}");
        assert_eq!(clamped["duration_seconds"], json!(0), "{clamped}");
    }
}

#[tokio::test]
async fn callable_excludes_ineligible_portal_logins() {
    let Some(test) = video_test().await else {
        return;
    };
    let tag = unique_tag("callable-excl");
    let (manager, manager_bearer) = colleague(&test, "callable-excl", "patient_manager").await;

    let seed_named_portal = |suffix: &str| {
        let pool = test.pool.clone();
        let tag = tag.clone();
        let suffix = suffix.to_string();
        async move {
            let portal = seed_user(&pool, &format!("{tag}-{suffix}"), "patient").await;
            sqlx::query("UPDATE users SET name = $2 WHERE id = $1")
                .bind(portal)
                .bind(format!("Portal {tag} {suffix}"))
                .execute(&pool)
                .await
                .unwrap();
            portal
        }
    };

    // Eligible portal login with one allowed patient and one patient denied by
    // patient_view_rules (must keep only the allowed patient in shared_patients).
    let eligible_portal = seed_named_portal("eligible").await;
    let eligible_patient = seed_patient(&test.pool, test.admin_id, &format!("{tag}-elig")).await;
    seed_patient_assignment(&test.pool, eligible_patient, manager, test.admin_id).await;
    seed_patient_assignment(&test.pool, eligible_patient, eligible_portal, test.admin_id).await;
    let partial_denied_patient =
        seed_patient(&test.pool, test.admin_id, &format!("{tag}-pdeny")).await;
    seed_patient_assignment(&test.pool, partial_denied_patient, manager, test.admin_id).await;
    seed_patient_assignment(
        &test.pool,
        partial_denied_patient,
        eligible_portal,
        test.admin_id,
    )
    .await;
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
               user_id, granted_for_role, resource_type, scope_type, resource_id,
               capability, effect, reason, granted_by
           ) VALUES ($1, 'patient_manager', 'patient', 'record', $2, 'view', 'deny',
                     'callable partial view deny test', $3)"#,
    )
    .bind(manager)
    .bind(partial_denied_patient)
    .bind(test.admin_id)
    .execute(&test.pool)
    .await
    .unwrap();

    // 1. Inactive portal login.
    let inactive_portal = seed_named_portal("inactive-user").await;
    let inactive_user_patient =
        seed_patient(&test.pool, test.admin_id, &format!("{tag}-inactu")).await;
    seed_patient_assignment(&test.pool, inactive_user_patient, manager, test.admin_id).await;
    seed_patient_assignment(
        &test.pool,
        inactive_user_patient,
        inactive_portal,
        test.admin_id,
    )
    .await;
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(inactive_portal)
        .execute(&test.pool)
        .await
        .unwrap();

    // 2. Inactive patient (`is_active = false`) and non-active lifecycle patient (`lifecycle_status = 'inactive'`).
    let inactive_patient_portal = seed_named_portal("inactive-patient").await;
    let inactive_patient = seed_patient(&test.pool, test.admin_id, &format!("{tag}-inactp")).await;
    seed_patient_assignment(&test.pool, inactive_patient, manager, test.admin_id).await;
    seed_patient_assignment(
        &test.pool,
        inactive_patient,
        inactive_patient_portal,
        test.admin_id,
    )
    .await;
    sqlx::query("UPDATE patients SET is_active = false WHERE id = $1")
        .bind(inactive_patient)
        .execute(&test.pool)
        .await
        .unwrap();

    let archived_patient_portal = seed_named_portal("lifecycle-inactive").await;
    let archived_patient = seed_patient(&test.pool, test.admin_id, &format!("{tag}-archp")).await;
    seed_patient_assignment(&test.pool, archived_patient, manager, test.admin_id).await;
    seed_patient_assignment(
        &test.pool,
        archived_patient,
        archived_patient_portal,
        test.admin_id,
    )
    .await;
    sqlx::query("UPDATE patients SET lifecycle_status = 'inactive' WHERE id = $1")
        .bind(archived_patient)
        .execute(&test.pool)
        .await
        .unwrap();

    // 3. Revoked assignments (both staff side and portal side).
    let revoked_staff_portal = seed_named_portal("revoked-staff").await;
    let revoked_staff_patient =
        seed_patient(&test.pool, test.admin_id, &format!("{tag}-revs")).await;
    seed_patient_assignment(&test.pool, revoked_staff_patient, manager, test.admin_id).await;
    seed_patient_assignment(
        &test.pool,
        revoked_staff_patient,
        revoked_staff_portal,
        test.admin_id,
    )
    .await;
    revoke_assignment(&test.pool, revoked_staff_patient, manager).await;

    let revoked_portal_user = seed_named_portal("revoked-portal").await;
    let revoked_portal_patient =
        seed_patient(&test.pool, test.admin_id, &format!("{tag}-revp")).await;
    seed_patient_assignment(&test.pool, revoked_portal_patient, manager, test.admin_id).await;
    seed_patient_assignment(
        &test.pool,
        revoked_portal_patient,
        revoked_portal_user,
        test.admin_id,
    )
    .await;
    revoke_assignment(&test.pool, revoked_portal_patient, revoked_portal_user).await;

    // 4. 18+ `lead_guardian` excluded; <18 `lead_guardian` still included.
    let adult_guardian_portal = seed_named_portal("guardian-18").await;
    let adult_child = seed_patient(&test.pool, test.admin_id, &format!("{tag}-g18")).await;
    sqlx::query(
        "UPDATE patients SET birth_date = CURRENT_DATE - INTERVAL '19 years' WHERE id = $1",
    )
    .bind(adult_child)
    .execute(&test.pool)
    .await
    .unwrap();
    seed_patient_assignment(&test.pool, adult_child, manager, test.admin_id).await;
    seed_patient_assignment(
        &test.pool,
        adult_child,
        adult_guardian_portal,
        test.admin_id,
    )
    .await;
    sqlx::query(
        "UPDATE patient_assignments SET source = 'lead_guardian'
         WHERE patient_id = $1 AND user_id = $2",
    )
    .bind(adult_child)
    .bind(adult_guardian_portal)
    .execute(&test.pool)
    .await
    .unwrap();

    let minor_guardian_portal = seed_named_portal("guardian-minor").await;
    let minor_child = seed_patient(&test.pool, test.admin_id, &format!("{tag}-g10")).await;
    sqlx::query(
        "UPDATE patients SET birth_date = CURRENT_DATE - INTERVAL '10 years' WHERE id = $1",
    )
    .bind(minor_child)
    .execute(&test.pool)
    .await
    .unwrap();
    seed_patient_assignment(&test.pool, minor_child, manager, test.admin_id).await;
    seed_patient_assignment(
        &test.pool,
        minor_child,
        minor_guardian_portal,
        test.admin_id,
    )
    .await;
    sqlx::query(
        "UPDATE patient_assignments SET source = 'lead_guardian'
         WHERE patient_id = $1 AND user_id = $2",
    )
    .bind(minor_child)
    .bind(minor_guardian_portal)
    .execute(&test.pool)
    .await
    .unwrap();

    // 5. `patient_view_rules` denial for the portal login's only shared patient.
    let denied_portal = seed_named_portal("view-denied").await;
    let denied_patient = seed_patient(&test.pool, test.admin_id, &format!("{tag}-vdeny")).await;
    seed_patient_assignment(&test.pool, denied_patient, manager, test.admin_id).await;
    seed_patient_assignment(&test.pool, denied_patient, denied_portal, test.admin_id).await;
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
               user_id, granted_for_role, resource_type, scope_type, resource_id,
               capability, effect, reason, granted_by
           ) VALUES ($1, 'patient_manager', 'patient', 'record', $2, 'view', 'deny',
                     'callable full view deny test', $3)"#,
    )
    .bind(manager)
    .bind(denied_patient)
    .bind(test.admin_id)
    .execute(&test.pool)
    .await
    .unwrap();

    // 6. Lead-only login.
    let (lead_only_portal, _) = seed_lead_only_login(
        &test,
        &manager_bearer,
        &format!("Portal {tag} lead-only"),
        &format!("{tag}-lead-only@example.com"),
    )
    .await;

    let people = callable_of(&test.app, &manager_bearer, &tag).await;
    let returned_ids = ids_of(&people, "id");
    assert_eq!(
        users(&returned_ids),
        users(&[eligible_portal, minor_guardian_portal]),
        "{people:?}"
    );
    for excluded in [
        inactive_portal,
        inactive_patient_portal,
        archived_patient_portal,
        revoked_staff_portal,
        revoked_portal_user,
        adult_guardian_portal,
        denied_portal,
        lead_only_portal,
    ] {
        assert!(!returned_ids.contains(&excluded), "{excluded}: {people:?}");
    }
    let eligible_row = people
        .iter()
        .find(|person| person["id"] == json!(eligible_portal))
        .expect("eligible portal");
    let shared = eligible_row["shared_patients"]
        .as_array()
        .expect("shared_patients");
    assert_eq!(
        ids_of(shared, "id"),
        vec![eligible_patient],
        "{eligible_row}"
    );
}

#[tokio::test]
async fn callable_search_treats_underscore_percent_and_backslash_as_literals() {
    let Some(test) = video_test().await else {
        return;
    };
    let tag = unique_tag("callable-esc");
    let (manager, manager_bearer) = colleague(&test, "callable-esc", "patient_manager").await;

    let seed_staff_named = |suffix: &str, name: String| {
        let pool = test.pool.clone();
        let tag = tag.clone();
        let suffix = suffix.to_string();
        async move {
            let id = seed_user(&pool, &format!("{tag}-s-{suffix}"), "interpreter").await;
            sqlx::query("UPDATE users SET name = $2 WHERE id = $1")
                .bind(id)
                .bind(name)
                .execute(&pool)
                .await
                .unwrap();
            id
        }
    };
    let seed_portal_named = |suffix: &str, name: String| {
        let pool = test.pool.clone();
        let tag = tag.clone();
        let suffix = suffix.to_string();
        let admin_id = test.admin_id;
        async move {
            let portal = seed_user(&pool, &format!("{tag}-p-{suffix}"), "patient").await;
            sqlx::query("UPDATE users SET name = $2 WHERE id = $1")
                .bind(portal)
                .bind(name)
                .execute(&pool)
                .await
                .unwrap();
            let patient = seed_patient(&pool, admin_id, &format!("{tag}-pt-{suffix}")).await;
            seed_patient_assignment(&pool, patient, manager, admin_id).await;
            seed_patient_assignment(&pool, patient, portal, admin_id).await;
            portal
        }
    };

    let staff_under = seed_staff_named("under", format!("Staff {tag}_u")).await;
    let staff_plain_u = seed_staff_named("plainu", format!("Staff {tag}xu")).await;
    let staff_slash = seed_staff_named("slash", format!(r"Staff {tag}\s")).await;
    let staff_plain_s = seed_staff_named("plains", format!("Staff {tag}s")).await;
    let staff_pct = seed_staff_named("pct", format!("Staff {tag}%p")).await;
    let staff_plain_p = seed_staff_named("plainp", format!("Staff {tag}xp")).await;

    let portal_under = seed_portal_named("under", format!("Portal {tag}_u")).await;
    let portal_plain_u = seed_portal_named("plainu", format!("Portal {tag}xu")).await;
    let portal_slash = seed_portal_named("slash", format!(r"Portal {tag}\s")).await;
    let portal_plain_s = seed_portal_named("plains", format!("Portal {tag}s")).await;
    let portal_pct = seed_portal_named("pct", format!("Portal {tag}%p")).await;
    let portal_plain_p = seed_portal_named("plainp", format!("Portal {tag}xp")).await;

    let under = callable_of(&test.app, &manager_bearer, &format!("{tag}_u")).await;
    assert_eq!(
        users(&ids_of(&under, "id")),
        users(&[staff_under, portal_under]),
        "{under:?}"
    );
    assert!(!ids_of(&under, "id").contains(&staff_plain_u));
    assert!(!ids_of(&under, "id").contains(&portal_plain_u));

    let slash = callable_of(&test.app, &manager_bearer, &format!("{tag}%5Cs")).await;
    assert_eq!(
        users(&ids_of(&slash, "id")),
        users(&[staff_slash, portal_slash]),
        "{slash:?}"
    );
    assert!(!ids_of(&slash, "id").contains(&staff_plain_s));
    assert!(!ids_of(&slash, "id").contains(&portal_plain_s));

    let pct = callable_of(&test.app, &manager_bearer, &format!("{tag}%25p")).await;
    assert_eq!(
        users(&ids_of(&pct, "id")),
        users(&[staff_pct, portal_pct]),
        "{pct:?}"
    );
    assert!(!ids_of(&pct, "id").contains(&staff_plain_p));
    assert!(!ids_of(&pct, "id").contains(&portal_plain_p));
}

#[tokio::test]
async fn the_initiator_leaving_a_rung_call_without_presence_keeps_it_open() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, manager_bearer) = colleague(&test, "leave-rung-zero", "patient_manager").await;
    let (ceo, _) = colleague(&test, "leave-rung-zero", "ceo").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo]).await;
    let (has_staff_joined, presence_rows): (bool, i64) = sqlx::query_as(
        "SELECT c.staff_joined_at IS NOT NULL,
                (SELECT count(*) FROM video_call_presence WHERE call_id = c.id)
         FROM video_calls c
         WHERE c.id = $1",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert!(has_staff_joined);
    assert_eq!(presence_rows, 0);

    assert_eq!(
        post_action(&test.app, &manager_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_ended").await,
        0
    );
    assert_eq!(
        event_count(&test.pool, call_id, "video_call.ended").await,
        0
    );
    assert!(test.livekit.calls("DeleteRoom").is_empty());
}

#[tokio::test]
async fn a_lead_only_login_is_refused_by_video_calls_and_cannot_be_called() {
    let Some(test) = video_test().await else {
        return;
    };
    let tag = unique_tag("video-lead-only");
    let (_, manager_bearer) = colleague(&test, "video-lead-only", "patient_manager").await;
    let (ceo, _) = colleague(&test, "video-lead-only", "ceo").await;
    let (lead_user, lead_bearer) = seed_lead_only_login(
        &test,
        &manager_bearer,
        &format!("Lead {tag}"),
        &format!("{tag}@example.com"),
    )
    .await;
    let other_call = started_call(&test, &manager_bearer, &[ceo]).await;

    // Plan 4: lead-only logins pass lead_portal_guard on /video-calls/* so they
    // can receive lead video calls, but still see no calls they are not part of
    // and cannot be called without an explicit lead_id.
    let (status, active) = call_api(&test.app, "GET", "/active", &lead_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["calls"], json!([]), "{active}");
    for path in [format!("/{other_call}"), format!("/{}", Uuid::new_v4())] {
        let (status, body) = call_api(&test.app, "GET", &path, &lead_bearer, None, None).await;
        assert_code(status, &body, StatusCode::NOT_FOUND, "not_found");
    }

    let (status, refused) = create_with(&test.app, &manager_bearer, &[lead_user], None).await;
    assert_refused(status, &refused, &[lead_user]);
    assert_eq!(call_count(&test.pool, lead_user).await, 0);

    let people = callable_of(&test.app, &manager_bearer, &tag).await;
    assert!(!ids_of(&people, "id").contains(&lead_user), "{people:?}");
}

#[tokio::test]
async fn staff_can_reinvite_a_ceo_who_left_while_the_conference_continues() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "ring-left", "patient_manager").await;
    let (ceo, ceo_bearer) = colleague(&test, "ring-left", "ceo").await;
    let (concierge, _) = colleague(&test, "ring-left", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    connect(&test, call_id, &[manager, ceo, concierge]).await;

    assert_eq!(
        post_action(&test.app, &ceo_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        participant_state(&view_of(&test.app, &manager_bearer, call_id).await, ceo),
        "left"
    );
    let (status, body) = ring(&test.app, &manager_bearer, call_id, ceo).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(participant_state(&body, ceo), "invited");
    assert_eq!(body["participants"].as_array().unwrap().len(), 3);
    let (status, body) = ring(&test.app, &manager_bearer, call_id, ceo).await;
    assert_code(
        status,
        &body,
        StatusCode::CONFLICT,
        "video_call_rung_recently",
    );
    let (status, body) = join(&test.app, &ceo_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["token"].is_string());
    lifecycle::record_join(&test.state, call_id, ceo, "ceo-return", Utc::now())
        .await
        .unwrap();
    let view = view_of(&test.app, &manager_bearer, call_id).await;
    assert_eq!(participant_state(&view, ceo), "present");
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_participant_rung").await,
        1
    );
}

#[tokio::test]
async fn a_second_caller_gets_busy_and_only_a_silent_notice_is_delivered() {
    let Some(test) = video_test().await else {
        return;
    };
    let (ceo, owner) = colleague(&test, "busy", "ceo").await;
    let (peer, _) = colleague(&test, "busy", "interpreter").await;
    let (_, caller) = colleague(&test, "busy", "patient_manager").await;
    let (available, _) = colleague(&test, "busy", "concierge").await;
    let first = started_call(&test, &owner, &[peer]).await;
    connect(&test, first, &[ceo, peer]).await;

    let (status, body) = create_with(&test.app, &caller, &[ceo], None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let second = call_id_of(&body);
    let (status, body) = join(&test.app, &caller, second).await;
    assert_code(status, &body, StatusCode::CONFLICT, "video_call_busy");
    assert!(body.get("token").is_none());
    wait_for_events(&test.pool, second, "video_call.ended", 1).await;
    assert_eq!(
        notified(&test.pool, second, "video_call_missed").await,
        vec![ceo]
    );
    assert!(
        notified(&test.pool, second, "video_call_invite")
            .await
            .is_empty()
    );
    assert_eq!(
        event_count(&test.pool, second, "video_call.ringing").await,
        0
    );
    assert!(end_state(&test.pool, second).await.0);
    assert_eq!(
        participant_state(&view_of(&test.app, &owner, first).await, ceo),
        "present"
    );

    let group = started_call(&test, &caller, &[ceo, available]).await;
    let view = view_of(&test.app, &caller, group).await;
    assert_eq!(participant_state(&view, ceo), "busy");
    assert_eq!(
        notified(&test.pool, group, "video_call_missed").await,
        vec![ceo]
    );
    assert_eq!(
        notified(&test.pool, group, "video_call_invite").await,
        vec![available]
    );
    let (status, body) = join(&test.app, &owner, group).await;
    assert_code(
        status,
        &body,
        StatusCode::CONFLICT,
        "video_call_already_connected",
    );
    assert_eq!(
        post_action(&test.app, &owner, first, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(join(&test.app, &owner, group).await.0, StatusCode::OK);
}

#[tokio::test]
async fn ring_again_cooldown_respects_staff_joined_at_after_long_prejoin() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "ring-prejoin", "patient_manager").await;
    let (ceo, _) = colleague(&test, "ring-prejoin", "ceo").await;
    let (concierge, _) = colleague(&test, "ring-prejoin", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    connect(&test, call_id, &[manager]).await;

    // Simulate >30s spent on the camera check: `created_at` and `invited_at`
    // are 60s in the past, while `staff_joined_at` is still `now()`.
    sqlx::query("UPDATE video_calls SET created_at = now() - interval '60 seconds' WHERE id = $1")
        .bind(call_id)
        .execute(&test.pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE video_call_participants SET invited_at = now() - interval '60 seconds'
         WHERE call_id = $1 AND user_id = $2",
    )
    .bind(call_id)
    .bind(ceo)
    .execute(&test.pool)
    .await
    .unwrap();

    let (status, body) = ring(&test.app, &manager_bearer, call_id, ceo).await;
    assert_code(
        status,
        &body,
        StatusCode::CONFLICT,
        "video_call_rung_recently",
    );
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_participant_rung").await,
        0
    );

    // Once `staff_joined_at` is older than 30s too, re-ringing is allowed.
    sqlx::query(
        "UPDATE video_calls SET staff_joined_at = now() - interval '35 seconds' WHERE id = $1",
    )
    .bind(call_id)
    .execute(&test.pool)
    .await
    .unwrap();
    let (status, view) = ring(&test.app, &manager_bearer, call_id, ceo).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_participant_rung").await,
        1
    );

    // Immediately re-ringing again is still blocked by the fresh `invited_at`.
    let (status, body) = ring(&test.app, &manager_bearer, call_id, ceo).await;
    assert_code(
        status,
        &body,
        StatusCode::CONFLICT,
        "video_call_rung_recently",
    );
}

#[tokio::test]
async fn ring_again_replaces_invitation_atomically_so_closing_produces_missed_notice() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "ring-replace", "patient_manager").await;
    let (ceo, _) = colleague(&test, "ring-replace", "ceo").await;
    let (concierge, _) = colleague(&test, "ring-replace", "concierge").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    connect(&test, call_id, &[manager]).await;

    let invite_ids = |call_id: Uuid, user_id: Uuid| {
        let pool = test.pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM user_notifications
                 WHERE entity_type = 'video_call' AND entity_id = $1
                   AND kind = 'video_call_invite' AND user_id = $2
                 ORDER BY created_at, id",
            )
            .bind(call_id)
            .bind(user_id)
            .fetch_all(&pool)
            .await
            .unwrap()
        }
    };

    let old_ids = invite_ids(call_id, ceo).await;
    assert_eq!(old_ids.len(), 1, "{old_ids:?}");
    invited_ago(&test.pool, call_id, ceo, 60).await;
    let ringing_before = event_count(&test.pool, call_id, "video_call.ringing").await;
    let updated_before = event_count(&test.pool, call_id, "video_call.updated").await;

    let (status, view) = ring(&test.app, &manager_bearer, call_id, ceo).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    wait_for_events(
        &test.pool,
        call_id,
        "video_call.updated",
        updated_before + 1,
    )
    .await;
    wait_for_events(
        &test.pool,
        call_id,
        "video_call.ringing",
        ringing_before + 1,
    )
    .await;

    let new_ids = invite_ids(call_id, ceo).await;
    assert_eq!(new_ids.len(), 1, "{new_ids:?}");
    assert_ne!(new_ids[0], old_ids[0]);
    let deleted_event: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM realtime_events
             WHERE event_type = 'notification.deleted'
               AND entity_type = 'notification'
               AND entity_id = $1
               AND $2 = ANY(target_user_ids)
         )",
    )
    .bind(old_ids[0])
    .bind(ceo)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert!(deleted_event);
    let created_event: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM realtime_events
             WHERE event_type = 'notification.created'
               AND entity_type = 'notification'
               AND entity_id = $1
               AND $2 = ANY(target_user_ids)
         )",
    )
    .bind(new_ids[0])
    .bind(ceo)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert!(created_event);

    assert_eq!(
        post_action(&test.app, &manager_bearer, call_id, "end").await,
        StatusCode::NO_CONTENT
    );
    assert!(
        notified(&test.pool, call_id, "video_call_invite")
            .await
            .is_empty()
    );
    let missed = notified(&test.pool, call_id, "video_call_missed").await;
    assert_eq!(users(&missed), users(&[ceo, concierge]), "{missed:?}");
    assert_eq!(
        missed.iter().filter(|user| **user == ceo).count(),
        1,
        "{missed:?}"
    );

    // Concurrent close winning the `video_calls FOR UPDATE` lock while
    // `notify::ring_again` waits on `FOR SHARE`: the old invite row is NOT
    // deleted ahead of the lock, so closing still produces `video_call_missed`.
    let race_call = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    connect(&test, race_call, &[manager]).await;
    assert_eq!(invite_ids(race_call, ceo).await.len(), 1);

    let mut end_tx = test.pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM video_calls WHERE id = $1 FOR UPDATE")
        .bind(race_call)
        .execute(&mut *end_tx)
        .await
        .unwrap();
    let state = test.state.clone();
    let ring_task = tokio::spawn(async move {
        notify::ring_again(&state, race_call, manager, ceo).await;
    });
    wait_for_a_lock_wait(&test.pool).await;
    let closed = lifecycle::close_call_in_tx(
        &mut end_tx,
        race_call,
        lifecycle::EndReason::EndedByStaff,
        Some(manager),
    )
    .await
    .unwrap()
    .expect("closed call");
    end_tx.commit().await.unwrap();
    ring_task.await.unwrap();
    lifecycle::after_close(&test.state, &closed).await;

    assert!(
        notified(&test.pool, race_call, "video_call_invite")
            .await
            .is_empty()
    );
    let race_missed = notified(&test.pool, race_call, "video_call_missed").await;
    assert_eq!(
        race_missed.iter().filter(|user| **user == ceo).count(),
        1,
        "{race_missed:?}"
    );
}

// --- Lifecycle fixes of 2026-12-22 -------------------------------------------

/// `user` connected on `session` through the signed webhook.
async fn webhook_join(test: &VideoTest, call_id: Uuid, user: Uuid, session: &str) -> StatusCode {
    let room = room_name(&test.pool, call_id).await;
    let body = participant_event(
        "participant_joined",
        &room,
        &user.to_string(),
        session,
        Utc::now(),
    );
    send_webhook(&test.app, &body).await
}

async fn reads_call(test: &VideoTest, bearer: &str, call_id: Uuid) -> StatusCode {
    call_api(&test.app, "GET", &format!("/{call_id}"), bearer, None, None)
        .await
        .0
}

#[tokio::test]
async fn a_request_is_judged_by_its_own_session_and_a_join_moves_the_call_to_it() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "own-session", "patient_manager").await;
    let (ceo, first) = colleague(&test, "own-session", "ceo").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo]).await;
    assert_eq!(join(&test.app, &first, call_id).await.0, StatusCode::OK);
    connect(&test, call_id, &[manager, ceo]).await;

    // The session that joined is signed out; another browser is signed in.
    sqlx::query("UPDATE token_families SET is_revoked = true WHERE user_id = $1")
        .bind(ceo)
        .execute(&test.pool)
        .await
        .unwrap();
    let second = sign_in(&test.pool, ceo, "ceo").await;
    assert_eq!(reads_call(&test, &second, call_id).await, StatusCode::OK);
    // The revoked session gains nothing from the live one.
    assert_eq!(
        reads_call(&test, &first, call_id).await,
        StatusCode::NOT_FOUND
    );
    let (status, body) = join(&test.app, &first, call_id).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(body.get("token").is_none());
    let (_, active) = call_api(&test.app, "GET", "/active", &first, None, None).await;
    assert_eq!(active["calls"], json!([]), "{active}");
    // The connection the signed-out session holds still goes.
    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.participants_removed, 1, "{outcome:?}");
    assert_eq!(removed_identities(&test.livekit), users(&[ceo]));

    assert_eq!(join(&test.app, &second, call_id).await.0, StatusCode::OK);
    assert_eq!(
        webhook_join(&test, call_id, ceo, "PA_second").await,
        StatusCode::OK
    );
    assert!(is_present(&test.pool, call_id, ceo).await);
    assert_eq!(test.livekit.calls("RemoveParticipant").len(), 1);

    // A third browser takes the call over: the second one is disconnected
    // first, and its late leave does not end the new connection.
    let third = sign_in(&test.pool, ceo, "ceo").await;
    assert_eq!(join(&test.app, &third, call_id).await.0, StatusCode::OK);
    assert_eq!(test.livekit.calls("RemoveParticipant").len(), 2);
    assert_eq!(
        webhook_join(&test, call_id, ceo, "PA_third").await,
        StatusCode::OK
    );
    assert_eq!(
        post_action(&test.app, &second, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert!(is_present(&test.pool, call_id, ceo).await);

    // Signing out the browser that holds the call disconnects it. The removal
    // runs in a background task of the logout, so wait for it (bounded).
    let (status, body) = api_request(&test.app, "POST", "/auth/logout", &third, None, None).await;
    assert!(status.is_success(), "{status} {body}");
    for _ in 0..200 {
        if test.livekit.calls("RemoveParticipant").len() == 3 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(test.livekit.calls("RemoveParticipant").len(), 3);
}

#[tokio::test]
async fn a_new_invitation_rings_its_full_time_but_the_call_not_for_ever() {
    let Some(test) = video_test().await else {
        return;
    };
    let (manager, manager_bearer) = colleague(&test, "ring-late", "patient_manager").await;
    let (ceo, _) = colleague(&test, "ring-late", "ceo").await;
    let call_id = started_call(&test, &manager_bearer, &[ceo]).await;
    connect(&test, call_id, &[manager]).await;
    invited_ago(&test.pool, call_id, ceo, 110).await;
    let (status, view) = ring(&test.app, &manager_bearer, call_id, ceo).await;
    assert_eq!(status, StatusCode::OK, "{view}");

    let now = Utc::now();
    let tick = |seconds| now + chrono::Duration::seconds(seconds);
    // 200 s after the first staff join, 90 s after the new invitation.
    let outcome = reconcile::reconcile_open_calls(&test.state, tick(90)).await;
    assert_eq!(outcome.closed_missed, 0, "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    let outcome = reconcile::reconcile_open_calls(&test.state, tick(125)).await;
    assert_eq!(outcome.closed_missed, 1, "{outcome:?}");

    // Ten minutes in all, however fresh the last invitation is.
    let call_id = started_call(&test, &manager_bearer, &[ceo]).await;
    connect(&test, call_id, &[manager]).await;
    invited_ago(&test.pool, call_id, ceo, 560).await;
    let (status, view) = ring(&test.app, &manager_bearer, call_id, ceo).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.closed_missed, 0, "{outcome:?}");
    let later = Utc::now() + chrono::Duration::seconds(60);
    let outcome = reconcile::reconcile_open_calls(&test.state, later).await;
    assert_eq!(outcome.closed_missed, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("missed".to_string()))
    );
}

#[tokio::test]
async fn a_close_waits_for_somebody_joining_but_not_for_ever() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "join-hold").await;
    let (call_id, room) = connected_call(&test, &case).await;
    let staff_left_ago = |seconds: f64| {
        let pool = test.pool.clone();
        async move {
            sqlx::query(
                "UPDATE video_call_presence
                 SET joined_at = now() - interval '20 minutes',
                     left_at = now() - make_interval(secs => $3)
                 WHERE call_id = $1 AND user_id = $2",
            )
            .bind(call_id)
            .bind(case.manager)
            .bind(seconds)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    staff_left_ago(70.0).await;
    test.livekit.set_room(&room, &[(case.portal, "PA_portal")]);

    // The manager holds a fresh token: 60 s are over, the call waits.
    assert_eq!(
        join(&test.app, &case.manager_bearer, call_id).await.0,
        StatusCode::OK
    );
    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.closed_staff_left, 0, "{outcome:?}");
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    // Token after token without ever entering: three minutes, no longer.
    staff_left_ago(245.0).await;
    assert_eq!(
        join(&test.app, &case.manager_bearer, call_id).await.0,
        StatusCode::OK
    );
    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.closed_staff_left, 1, "{outcome:?}");
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("staff_left".to_string()))
    );
}

#[tokio::test]
async fn a_finished_room_does_not_close_the_call_somebody_is_just_joining() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "finish-hold").await;
    let (call_id, room) = connected_call(&test, &case).await;
    let finished = || {
        serde_json::to_vec(&json!({
            "event": "room_finished",
            "room": { "sid": "RM_synthetic01", "name": room },
            "id": format!("EV_{}", Uuid::new_v4().simple()),
            "createdAt": Utc::now().timestamp().to_string(),
        }))
        .unwrap()
    };

    // A late report: LiveKit still lists people in a room of this name.
    assert_eq!(send_webhook(&test.app, &finished()).await, StatusCode::OK);
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    test.livekit.remove_room(&room);
    assert_eq!(
        join(&test.app, &case.manager_bearer, call_id).await.0,
        StatusCode::OK
    );
    assert_eq!(send_webhook(&test.app, &finished()).await, StatusCode::OK);
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
    assert!(!is_present(&test.pool, call_id, case.portal).await);

    sqlx::query("UPDATE video_call_participants SET joining_until = now() WHERE call_id = $1")
        .bind(call_id)
        .execute(&test.pool)
        .await
        .unwrap();
    assert_eq!(send_webhook(&test.app, &finished()).await, StatusCode::OK);
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("completed".to_string()))
    );
}

#[tokio::test]
async fn the_last_leave_keeps_the_call_open_for_somebody_with_a_fresh_token() {
    let Some(test) = video_test().await else {
        return;
    };
    let (call_id, room, _, ceo, ceo_bearer) =
        last_one_in_the_database(&test, "leave-joining").await;
    test.livekit
        .set_room(&room, &[(ceo, session_of(ceo).as_str())]);
    assert_eq!(
        post_action(&test.app, &ceo_bearer, call_id, "leave").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));
}

#[tokio::test]
async fn staff_who_left_do_not_block_a_patient_and_cannot_come_back() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "left-staff").await;
    let (interpreter, interpreter_bearer) = colleague(&test, "left-staff", "interpreter").await;
    let call_id = started_call(&test, &case.manager_bearer, &[interpreter]).await;
    assert_eq!(
        join(&test.app, &interpreter_bearer, call_id).await.0,
        StatusCode::OK
    );
    connect(&test, call_id, &[case.manager, interpreter]).await;
    lifecycle::record_leave(
        &test.state,
        call_id,
        interpreter,
        Some(&session_of(interpreter)),
        Utc::now(),
    )
    .await
    .unwrap();

    let (status, view) = add(&test.app, &case.manager_bearer, call_id, case.portal, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(call_patient(&test.pool, call_id).await, Some(case.patient));

    let (status, body) = join(&test.app, &interpreter_bearer, call_id).await;
    assert_code(
        status,
        &body,
        StatusCode::FORBIDDEN,
        "video_call_not_allowed",
    );
    assert!(body.get("token").is_none());
    assert_eq!(
        reads_call(&test, &interpreter_bearer, call_id).await,
        StatusCode::NOT_FOUND
    );
    let (_, active) = call_api(&test.app, "GET", "/active", &interpreter_bearer, None, None).await;
    assert_eq!(active["calls"], json!([]), "{active}");
    let (status, refused) = ring(&test.app, &case.manager_bearer, call_id, interpreter).await;
    assert_refused(status, &refused, &[interpreter]);

    // The browser reconnecting by itself, without `/join`, is thrown out.
    assert_eq!(
        webhook_join(&test, call_id, interpreter, "PA_comeback").await,
        StatusCode::OK
    );
    assert_eq!(removed_identities(&test.livekit), users(&[interpreter]));
    assert!(!is_present(&test.pool, call_id, interpreter).await);
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_participant_removed").await,
        1
    );
}

#[tokio::test]
async fn an_open_invitation_blocks_adding_a_patient_until_it_is_declined() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "invited-staff").await;
    let (interpreter, interpreter_bearer) = colleague(&test, "invited-staff", "interpreter").await;
    let (concierge, _) = assigned(&test, &case, "invited-staff", "concierge").await;
    let call_id = started_call(&test, &case.manager_bearer, &[interpreter, concierge]).await;
    connect(&test, call_id, &[case.manager, concierge]).await;

    let (status, refused) = add(&test.app, &case.manager_bearer, call_id, case.portal, None).await;
    assert_refused(status, &refused, &[interpreter]);
    assert_eq!(
        post_action(&test.app, &interpreter_bearer, call_id, "decline").await,
        StatusCode::NO_CONTENT
    );
    let (status, view) = add(&test.app, &case.manager_bearer, call_id, case.portal, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let (status, body) = join(&test.app, &interpreter_bearer, call_id).await;
    assert_code(
        status,
        &body,
        StatusCode::FORBIDDEN,
        "video_call_not_allowed",
    );
}

#[tokio::test]
async fn a_join_racing_the_adding_of_a_patient_is_checked_again() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "join-race").await;
    let (interpreter, interpreter_bearer) = colleague(&test, "join-race", "interpreter").await;
    let call_id = started_call(&test, &case.manager_bearer, &[interpreter]).await;
    connect(&test, call_id, &[case.manager]).await;

    // The add holds the call row while the join has passed its first check.
    let mut adding = test.pool.begin().await.unwrap();
    sqlx::query("UPDATE video_calls SET patient_id = $2 WHERE id = $1")
        .bind(call_id)
        .bind(case.patient)
        .execute(&mut *adding)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO video_call_participants (call_id, user_id, invited_by) VALUES ($1, $2, $3)",
    )
    .bind(call_id)
    .bind(case.portal)
    .bind(case.manager)
    .execute(&mut *adding)
    .await
    .unwrap();
    let app = test.app.clone();
    let joining = tokio::spawn(async move { join(&app, &interpreter_bearer, call_id).await });
    wait_for_a_lock_wait(&test.pool).await;
    adding.commit().await.unwrap();
    let (status, body) = joining.await.unwrap();
    assert_code(
        status,
        &body,
        StatusCode::FORBIDDEN,
        "video_call_not_allowed",
    );
}

#[tokio::test]
async fn a_busy_person_who_is_rung_again_has_one_missed_entry() {
    let Some(test) = video_test().await else {
        return;
    };
    let (ceo, ceo_bearer) = colleague(&test, "one-missed", "ceo").await;
    let (peer, _) = colleague(&test, "one-missed", "interpreter").await;
    let (manager, manager_bearer) = colleague(&test, "one-missed", "patient_manager").await;
    let (concierge, _) = colleague(&test, "one-missed", "concierge").await;
    let other = started_call(&test, &ceo_bearer, &[peer]).await;
    connect(&test, other, &[ceo, peer]).await;

    let call_id = started_call(&test, &manager_bearer, &[ceo, concierge]).await;
    connect(&test, call_id, &[manager]).await;
    assert_eq!(
        notified(&test.pool, call_id, "video_call_missed").await,
        vec![ceo]
    );
    assert_eq!(
        post_action(&test.app, &ceo_bearer, other, "leave").await,
        StatusCode::NO_CONTENT
    );
    invited_ago(&test.pool, call_id, ceo, 60).await;
    let ringing = event_count(&test.pool, call_id, "video_call.ringing").await;
    let (status, view) = ring(&test.app, &manager_bearer, call_id, ceo).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    wait_for_events(&test.pool, call_id, "video_call.ringing", ringing + 1).await;

    assert_eq!(
        post_action(&test.app, &manager_bearer, call_id, "end").await,
        StatusCode::NO_CONTENT
    );
    let mut missed = notified(&test.pool, call_id, "video_call_missed").await;
    let mut expected = vec![ceo, concierge];
    missed.sort();
    expected.sort();
    assert_eq!(missed, expected);
}
