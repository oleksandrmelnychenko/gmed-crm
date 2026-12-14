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
    FakeMailApi, PatientCase, VideoTest, audit_count, call_api, call_count, call_events,
    call_id_of, call_notices, connected_call, end_state, events_of, join, participant_state,
    patient_case, removed_identities, revoke_assignment, room_name, seed_patient,
    seed_patient_assignment, seed_user, sign_in, start_fake_mail_api, token_claims, unique_tag,
    users, video_test, video_test_with_mail, view_of, wait_for_events,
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
    assert_eq!(checks.len(), 1, "{checks:?}");
    assert_eq!(checks[0].0, "video_calls_kind_check", "{checks:?}");
    for kind in ["'direct'", "'appointment'", "'group'"] {
        assert!(checks[0].1.contains(kind), "{checks:?}");
    }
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

    // An ended call is history every participant reads.
    assert_eq!(
        post_action(&test.app, &case.manager_bearer, call_id, "end").await,
        StatusCode::NO_CONTENT
    );
    let view = view_of(&test.app, &interpreter_bearer, call_id).await;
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

/// Waits until another connection waits for a row lock in this database.
async fn wait_for_a_lock_wait(pool: &PgPool) {
    support::wait_until("a connection waiting for a lock", || async {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
                            WHERE datname = current_database() AND wait_event_type = 'Lock')",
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
