use crate::imaging_api::{assign, bearer, seed_patient, seed_user, send_json};
use crate::support;

use axum::http::StatusCode;
use chrono::Utc;
use serde_json::{Value, json};
use uuid::Uuid;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

#[tokio::test]
async fn a_patient_keeps_own_measurements_and_picks_the_widgets() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (ctx.app, ctx.pool, ctx.admin_id);
    let tag = format!("self-measure-{}", Uuid::new_v4().simple());
    let mut people = Vec::new();
    let mut patients = Vec::new();
    for name in ["a", "b"] {
        let tag = format!("{tag}-{name}");
        let user = seed_user(&pool, &tag, "patient").await;
        let patient = seed_patient(&pool, admin_id, &tag).await;
        assign(&pool, patient, user, admin_id).await;
        support::seed_active_portal_subscription(&pool, patient, admin_id).await;
        people.push(bearer(user, "patient"));
        patients.push(patient);
    }
    let (own, other) = (&people[0], &people[1]);
    let entry = |metric: &str, value: f64, lower: Value| json!({ "metric": metric, "value": value, "value_secondary": lower, "measured_at": Utc::now() });
    let path = "/api/v1/me/measurements";

    let (status, body) = send_json(&app, "GET", path, own, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["widgets"].as_array().unwrap().len(), 6);
    assert_eq!(body["entries"], json!([]));

    let (status, created) = send_json(
        &app,
        "POST",
        path,
        own,
        Some(entry("glucose", 5.4, Value::Null)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let one = format!("{path}/{}", created["id"].as_str().unwrap());
    for refused in [
        entry("glucose", 95.0, Value::Null),
        entry("bmi", 24.0, Value::Null),
        entry("blood_pressure", 120.0, Value::Null),
        entry("blood_pressure", 80.0, json!(120.0)),
    ] {
        let (status, body) = send_json(&app, "POST", path, own, Some(refused)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }

    // Another patient neither changes nor deletes it.
    let changed = entry("glucose", 6.1, Value::Null);
    let (status, _) = send_json(&app, "POST", &one, other, Some(changed.clone())).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send_json(&app, "POST", &format!("{one}/delete"), other, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = send_json(&app, "GET", path, &bearer(admin_id, "ceo"), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let (status, _) = send_json(&app, "POST", &one, own, Some(changed)).await;
    assert_eq!(status, StatusCode::OK);
    let widgets = json!({ "widgets": ["glucose", "sleep"] });
    let (status, _) = send_json(&app, "PUT", &format!("{path}/widgets"), own, Some(widgets)).await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = send_json(&app, "GET", path, own, None).await;
    assert_eq!(body["entries"][0]["value"], json!(6.1));
    assert_eq!(body["widgets"], json!(["glucose", "sleep"]));

    // Whoever reads the vitals of the record reads these too, nobody else.
    let vitals = format!("/api/v1/patients/{}/vitals", patients[0]);
    for (role, assigned, expected) in [
        ("patient_manager", true, StatusCode::OK),
        ("patient_manager", false, StatusCode::FORBIDDEN),
        ("concierge", true, StatusCode::FORBIDDEN),
        ("billing", true, StatusCode::FORBIDDEN),
        ("sales", true, StatusCode::FORBIDDEN),
    ] {
        let user = seed_user(&pool, &format!("{tag}-{role}-{assigned}"), role).await;
        if assigned {
            assign(&pool, patients[0], user, admin_id).await;
        }
        let (status, body) = send_json(&app, "GET", &vitals, &bearer(user, role), None).await;
        assert_eq!(status, expected, "{role} assigned={assigned}: {body}");
        if expected == StatusCode::OK {
            assert_eq!(body["items"], json!([]));
            assert_eq!(body["patient_entries"][0]["value"], json!(6.1));
        }
    }

    let (status, _) = send_json(&app, "POST", &format!("{one}/delete"), own, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, body) = send_json(&app, "GET", path, own, None).await;
    assert_eq!(body["entries"], json!([]));
}
