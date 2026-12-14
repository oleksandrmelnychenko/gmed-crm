//! Video calls, part 2 (docs/superpowers/specs/2026-12-13-video-calls-design.md,
//! «Доповнення 14.12.2026»): a staff member calls up to five people at once;
//! colleagues call any colleague (owner's decision of 14.12.2026), a patient
//! only under the chat's rules for every staff member in the call; a request
//! with one person who may not take part is refused as a whole.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use crate::video_calls_api::{
    VideoTest, call_api, call_count, call_events, call_id_of, call_notices, events_of, join,
    patient_case, seed_patient, seed_patient_assignment, seed_user, sign_in, token_claims,
    unique_tag, users, video_test, wait_for_events,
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
