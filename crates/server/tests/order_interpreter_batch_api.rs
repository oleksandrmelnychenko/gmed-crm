//! Interpreter for several appointments of an order at once (planning stage
//! 5) and the planning readiness rule "an interpreter on every open medical
//! appointment". Synthetic data only.

use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::{Duration, NaiveDate};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

async fn json_request(
    app: &axum::Router,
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
    .bind(format!(
        "{tag}-{role}-{}@example.com",
        Uuid::new_v4().simple()
    ))
    .bind(format!("{role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, tag: &str, created_by: Uuid) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, 'Synthetic', $2, '1985-03-04', 'diverse', $3)
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("Patient {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_order(pool: &PgPool, tag: &str, patient_id: Uuid, created_by: Uuid) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, needs_description, created_by)
           VALUES ($1, $2, 'Synthetic planning order', $3)
           RETURNING id"#,
    )
    .bind(format!("A-BATCH-{tag}"))
    .bind(patient_id)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn assign_patient(pool: &PgPool, patient_id: Uuid, user_id: Uuid, assigned_by: Uuid) {
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(assigned_by)
    .execute(pool)
    .await
    .unwrap();
}

struct Fixture {
    app: axum::Router,
    pool: PgPool,
    tag: String,
    patient_id: Uuid,
    order_id: Uuid,
    pm_id: Uuid,
    pm: String,
}

async fn fixture() -> Option<Fixture> {
    let tag = format!("batch-interp-{}", Uuid::new_v4().simple());
    let ctx = support::suite_context(TEST_SECRET).await?;
    let pool = ctx.pool.clone();
    let patient_id = seed_patient(&pool, &tag, ctx.admin_id).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    assign_patient(&pool, patient_id, pm_id, ctx.admin_id).await;
    let order_id = seed_order(&pool, &tag, patient_id, pm_id).await;
    Some(Fixture {
        app: ctx.app,
        pool,
        tag,
        patient_id,
        order_id,
        pm_id,
        pm: bearer(pm_id, "patient_manager"),
    })
}

fn day(offset: i64) -> NaiveDate {
    gmed_server::app_time::today() + Duration::days(offset)
}

/// An appointment of the order (or of another order) without an interpreter.
async fn seed_visit(
    fx: &Fixture,
    order_id: Uuid,
    appointment_type: &str,
    date: NaiveDate,
    start: &str,
    end: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO appointments (
                patient_id, order_id, appointment_type, title, date, time_start, time_end,
                status, created_by
           ) VALUES ($1, $2, $3, $4, $5, $6::time, $7::time, 'confirmed', $8)
           RETURNING id"#,
    )
    .bind(fx.patient_id)
    .bind(order_id)
    .bind(appointment_type)
    .bind(format!("{appointment_type} {start}"))
    .bind(date)
    .bind(start)
    .bind(end)
    .bind(fx.pm_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap()
}

async fn assign_batch(
    fx: &Fixture,
    bearer: &str,
    interpreter_id: Option<Uuid>,
    appointment_ids: &[Uuid],
) -> (StatusCode, Value) {
    json_request(
        &fx.app,
        "POST",
        &format!(
            "/api/v1/orders/{}/appointments/assign-interpreter",
            fx.order_id
        ),
        bearer,
        Some(json!({
            "interpreter_id": interpreter_id,
            "appointment_ids": appointment_ids,
        })),
    )
    .await
}

async fn interpreter_of(fx: &Fixture, appointment_id: Uuid) -> Option<Uuid> {
    sqlx::query_scalar("SELECT interpreter_id FROM appointments WHERE id = $1")
        .bind(appointment_id)
        .fetch_one(&fx.pool)
        .await
        .unwrap()
}

async fn booking_notifications(fx: &Fixture, interpreter_id: Uuid) -> Vec<Value> {
    sqlx::query_scalar::<_, String>(
        r#"SELECT body FROM user_notifications
           WHERE user_id = $1 AND kind = 'interpreter_booking_assigned'
           ORDER BY created_at"#,
    )
    .bind(interpreter_id)
    .fetch_all(&fx.pool)
    .await
    .unwrap()
    .into_iter()
    .map(|body| serde_json::from_str(&body).unwrap())
    .collect()
}

async fn batch_audit_count(fx: &Fixture, appointment_ids: &[Uuid]) -> i64 {
    sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM audit_log
           WHERE action = 'assign_interpreter'
             AND entity_type = 'appointment'
             AND entity_id = ANY($1)
             AND context ->> 'batch' = 'true'"#,
    )
    .bind(appointment_ids)
    .fetch_one(&fx.pool)
    .await
    .unwrap()
}

async fn readiness(fx: &Fixture) -> Value {
    let (status, detail) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/orders/{}", fx.order_id),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    detail["planning_preparation"].clone()
}

fn failure_ids(body: &Value) -> Vec<String> {
    body["failures"]
        .as_array()
        .unwrap_or_else(|| panic!("failures missing: {body}"))
        .iter()
        .map(|item| item["appointment_id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn batch_books_every_appointment_with_one_notification_and_audit_per_appointment() {
    let Some(fx) = fixture().await else {
        return;
    };
    let interpreter = seed_user(&fx.pool, &fx.tag, "interpreter").await;
    let first = seed_visit(&fx, fx.order_id, "medical", day(5), "09:00", "10:00").await;
    let second = seed_visit(&fx, fx.order_id, "medical", day(5), "11:00", "12:00").await;
    let third = seed_visit(&fx, fx.order_id, "non_medical", day(6), "09:00", "10:00").await;
    let ids = [first, second, third];

    let (status, body) = assign_batch(&fx, &fx.pm, Some(interpreter), &ids).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["appointments"].as_array().unwrap().len(), 3);
    for id in ids {
        assert_eq!(interpreter_of(&fx, id).await, Some(interpreter));
    }
    let response: Option<String> =
        sqlx::query_scalar("SELECT interpreter_response FROM appointments WHERE id = $1")
            .bind(first)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(response.as_deref(), Some("pending"));

    let notices = booking_notifications(&fx, interpreter).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0]["batch_count"], 3);
    assert_eq!(notices[0]["batch_last_date"], day(6).to_string());

    // The audit trail written in the transaction is immediately visible.
    assert_eq!(batch_audit_count(&fx, &ids).await, 3);

    // Booking the same interpreter again (a double click) is not news for
    // them and changes nothing: no notification, no further audit rows.
    let (status, body) = assign_batch(&fx, &fx.pm, Some(interpreter), &ids).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(booking_notifications(&fx, interpreter).await.len(), 1);
    for item in body["appointments"].as_array().unwrap() {
        assert_eq!(item["changed"], false, "{body}");
    }
    assert_eq!(batch_audit_count(&fx, &ids).await, 3);

    // A day with one new visit next to booked ones audits only the new one.
    let fourth = seed_visit(&fx, fx.order_id, "medical", day(5), "14:00", "15:00").await;
    let (status, body) =
        assign_batch(&fx, &fx.pm, Some(interpreter), &[first, second, fourth]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(batch_audit_count(&fx, &[first, second]).await, 2);
    assert_eq!(batch_audit_count(&fx, &[fourth]).await, 1);
}

#[tokio::test]
async fn batch_is_all_or_nothing_for_a_foreign_or_conflicting_appointment() {
    let Some(fx) = fixture().await else {
        return;
    };
    let interpreter = seed_user(&fx.pool, &fx.tag, "interpreter").await;
    let own = seed_visit(&fx, fx.order_id, "medical", day(7), "09:00", "10:00").await;
    let other_order = seed_order(
        &fx.pool,
        &format!("{}-other", fx.tag),
        fx.patient_id,
        fx.pm_id,
    )
    .await;
    let foreign = seed_visit(&fx, other_order, "medical", day(7), "13:00", "14:00").await;

    let (status, body) = assign_batch(&fx, &fx.pm, Some(interpreter), &[own, foreign]).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(failure_ids(&body), vec![foreign.to_string()]);
    assert_eq!(body["failures"][0]["code"], "not_in_order");
    assert_eq!(interpreter_of(&fx, own).await, None);
    assert!(booking_notifications(&fx, interpreter).await.is_empty());

    // The interpreter is booked elsewhere at the time of the second visit.
    let elsewhere_patient = seed_patient(&fx.pool, &format!("{}-else", fx.tag), fx.pm_id).await;
    sqlx::query(
        r#"INSERT INTO appointments (
                patient_id, appointment_type, title, date, time_start, time_end, status,
                created_by, interpreter_id, interpreter_response
           ) VALUES ($1, 'medical', 'Other patient', $2, '11:00', '12:00', 'confirmed', $3, $4, 'accepted')"#,
    )
    .bind(elsewhere_patient)
    .bind(day(8))
    .bind(fx.pm_id)
    .bind(interpreter)
    .execute(&fx.pool)
    .await
    .unwrap();
    let free = seed_visit(&fx, fx.order_id, "medical", day(8), "08:00", "09:00").await;
    let busy = seed_visit(&fx, fx.order_id, "medical", day(8), "11:30", "12:30").await;
    let (status, body) = assign_batch(&fx, &fx.pm, Some(interpreter), &[free, busy]).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(failure_ids(&body), vec![busy.to_string()]);
    assert_eq!(body["failures"][0]["code"], "schedule_conflict");
    assert_eq!(interpreter_of(&fx, free).await, None);
    assert_eq!(interpreter_of(&fx, busy).await, None);
    assert!(booking_notifications(&fx, interpreter).await.is_empty());
    assert_eq!(batch_audit_count(&fx, &[free, busy]).await, 0);
}

#[tokio::test]
async fn batch_refuses_a_blocked_interpreter_and_a_caller_without_rights() {
    let Some(fx) = fixture().await else {
        return;
    };
    let visit = seed_visit(&fx, fx.order_id, "medical", day(9), "09:00", "10:00").await;

    // An interpreter who is not active cannot be booked.
    let inactive = seed_user(&fx.pool, &format!("{}-off", fx.tag), "interpreter").await;
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(inactive)
        .execute(&fx.pool)
        .await
        .unwrap();
    let (status, body) = assign_batch(&fx, &fx.pm, Some(inactive), &[visit]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(interpreter_of(&fx, visit).await, None);

    // A blocked interpreter is not booked either, and nothing changes.
    let blocked = seed_user(&fx.pool, &format!("{}-blocked", fx.tag), "interpreter").await;
    sqlx::query(
        "INSERT INTO interpreter_profile_details (user_id, status, employment_kind) VALUES ($1, 'blocked', 'internal')",
    )
    .bind(blocked)
    .execute(&fx.pool)
    .await
    .unwrap();
    let (status, body) = assign_batch(&fx, &fx.pm, Some(blocked), &[visit]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["message"], "Interpreter is blocked");
    assert_eq!(interpreter_of(&fx, visit).await, None);
    assert!(booking_notifications(&fx, blocked).await.is_empty());

    let interpreter = seed_user(&fx.pool, &fx.tag, "interpreter").await;

    // Sales and interpreters do not assign interpreters.
    let sales = seed_user(&fx.pool, &fx.tag, "sales").await;
    let (status, _) = assign_batch(&fx, &bearer(sales, "sales"), Some(interpreter), &[visit]).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = assign_batch(
        &fx,
        &bearer(interpreter, "interpreter"),
        Some(interpreter),
        &[visit],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A patient manager without the patient cannot change its appointments.
    let stranger = seed_user(&fx.pool, &format!("{}-x", fx.tag), "patient_manager").await;
    let (status, body) = assign_batch(
        &fx,
        &bearer(stranger, "patient_manager"),
        Some(interpreter),
        &[visit],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(interpreter_of(&fx, visit).await, None);
}

#[tokio::test]
async fn batch_takes_the_interpreter_off_with_one_notice() {
    let Some(fx) = fixture().await else {
        return;
    };
    let interpreter = seed_user(&fx.pool, &fx.tag, "interpreter").await;
    let first = seed_visit(&fx, fx.order_id, "medical", day(10), "09:00", "10:00").await;
    let second = seed_visit(&fx, fx.order_id, "medical", day(11), "09:00", "10:00").await;
    let (status, body) = assign_batch(&fx, &fx.pm, Some(interpreter), &[first, second]).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = assign_batch(&fx, &fx.pm, None, &[first, second]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(interpreter_of(&fx, first).await, None);
    assert_eq!(interpreter_of(&fx, second).await, None);
    let removed: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM user_notifications
           WHERE user_id = $1 AND kind = 'interpreter_booking_removed'"#,
    )
    .bind(interpreter)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    assert_eq!(removed, 1);
}

#[tokio::test]
async fn the_pipeline_carries_the_interpreters_question() {
    let Some(fx) = fixture().await else {
        return;
    };
    let interpreter = seed_user(&fx.pool, &fx.tag, "interpreter").await;
    let asked = seed_visit(&fx, fx.order_id, "medical", day(15), "09:00", "10:00").await;
    let quiet = seed_visit(&fx, fx.order_id, "medical", day(16), "09:00", "10:00").await;
    let (status, body) = assign_batch(&fx, &fx.pm, Some(interpreter), &[asked, quiet]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{asked}/interpreter-response"),
        &bearer(interpreter, "interpreter"),
        Some(json!({ "response": "discussion_requested", "comment": "Where do we meet?" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, pipeline) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/orders/{}/pipeline", fx.order_id),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{pipeline}");
    let row = |id: Uuid| {
        pipeline["appointments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id.to_string())
            .unwrap_or_else(|| panic!("appointment missing: {pipeline}"))
            .clone()
    };
    assert_eq!(row(asked)["interpreter_response"], "discussion_requested");
    assert_eq!(
        row(asked)["interpreter_response_comment"],
        "Where do we meet?"
    );
    assert!(row(quiet)["interpreter_response_comment"].is_null());
}

#[tokio::test]
async fn readiness_needs_an_interpreter_on_every_open_medical_appointment() {
    let Some(fx) = fixture().await else {
        return;
    };
    let interpreter = seed_user(&fx.pool, &fx.tag, "interpreter").await;
    let (status, planning) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/orders/{}/planning-preparation", fx.order_id),
        &fx.pm,
        Some(json!({ "interpreter_required": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{planning}");
    assert_eq!(planning["interpreter_assignment_ready"], false);

    let first = seed_visit(&fx, fx.order_id, "medical", day(12), "09:00", "10:00").await;
    let second = seed_visit(&fx, fx.order_id, "medical", day(13), "09:00", "10:00").await;
    // A transfer without an interpreter does not hold the plan.
    seed_visit(&fx, fx.order_id, "non_medical", day(13), "11:00", "12:00").await;

    // One booked visit out of two is not enough any more.
    let (status, body) = assign_batch(&fx, &fx.pm, Some(interpreter), &[first]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let planning = readiness(&fx).await;
    assert_eq!(
        planning["interpreter_assignment_ready"], false,
        "{planning}"
    );
    assert_eq!(planning["interpreter_missing"], 1);
    assert!(
        planning["blocking_reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|reason| reason == "Interpreter is required but not assigned yet")
    );

    let (status, body) = assign_batch(&fx, &fx.pm, Some(interpreter), &[second]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let planning = readiness(&fx).await;
    assert_eq!(planning["interpreter_assignment_ready"], true, "{planning}");
    assert_eq!(planning["interpreter_confirmation_ready"], false);
    assert_eq!(planning["interpreter_unconfirmed"], 2);

    // Accepting one booking leaves the other one open.
    sqlx::query("UPDATE appointments SET interpreter_response = 'accepted' WHERE id = $1")
        .bind(first)
        .execute(&fx.pool)
        .await
        .unwrap();
    assert_eq!(
        readiness(&fx).await["interpreter_confirmation_ready"],
        false
    );
    sqlx::query("UPDATE appointments SET interpreter_response = 'accepted' WHERE id = $1")
        .bind(second)
        .execute(&fx.pool)
        .await
        .unwrap();
    assert_eq!(readiness(&fx).await["interpreter_confirmation_ready"], true);

    // A declined booking counts as missing again.
    sqlx::query("UPDATE appointments SET interpreter_response = 'declined' WHERE id = $1")
        .bind(second)
        .execute(&fx.pool)
        .await
        .unwrap();
    let planning = readiness(&fx).await;
    assert_eq!(planning["interpreter_assignment_ready"], false);
    assert_eq!(planning["interpreter_missing"], 1);
}

#[tokio::test]
async fn ceo_can_self_assign_as_interpreter_with_auto_accept_and_report_flow() {
    let Some(fx) = fixture().await else {
        return;
    };
    let ceo_id = seed_user(&fx.pool, &fx.tag, "ceo").await;
    let other_ceo_id = seed_user(&fx.pool, &fx.tag, "ceo").await;
    let teamlead_id = seed_user(&fx.pool, &fx.tag, "teamlead_interpreter").await;
    let ceo_bearer = bearer(ceo_id, "ceo");
    let teamlead_bearer = bearer(teamlead_id, "teamlead_interpreter");

    let visit = seed_visit(&fx, fx.order_id, "medical", day(-1), "09:00", "10:00").await;
    let second = seed_visit(&fx, fx.order_id, "medical", day(-1), "11:00", "12:00").await;

    // Only the CEO themselves appears in the interpreter picker and suggestions.
    let (status, ceo_meta) = json_request(
        &fx.app,
        "GET",
        "/api/v1/appointments/meta/interpreters",
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ceo_meta}");
    let ceo_meta_items = ceo_meta.as_array().unwrap();
    assert!(
        ceo_meta_items
            .iter()
            .any(|item| item["id"] == ceo_id.to_string() && item["assignable"] == true)
    );
    assert!(
        !ceo_meta_items
            .iter()
            .any(|item| item["id"] == other_ceo_id.to_string())
    );

    let (status, pm_meta) = json_request(
        &fx.app,
        "GET",
        "/api/v1/appointments/meta/interpreters",
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{pm_meta}");
    assert!(
        !pm_meta
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == ceo_id.to_string())
    );

    let (status, ceo_suggestions) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/appointments/{visit}/interpreter-suggestions"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ceo_suggestions}");
    assert!(
        ceo_suggestions
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["interpreter_id"] == ceo_id.to_string())
    );

    let (status, pm_suggestions) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/appointments/{visit}/interpreter-suggestions"),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{pm_suggestions}");
    assert!(
        !pm_suggestions
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["interpreter_id"] == ceo_id.to_string())
    );

    // PM and Teamlead cannot assign CEO; CEO cannot assign another CEO.
    let (status, _) = assign_batch(&fx, &fx.pm, Some(ceo_id), &[visit]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = assign_batch(&fx, &teamlead_bearer, Some(ceo_id), &[visit]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = assign_batch(&fx, &ceo_bearer, Some(other_ceo_id), &[visit]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // CEO self-assignment on the order batch immediately marks the booking accepted.
    let (status, body) = assign_batch(&fx, &ceo_bearer, Some(ceo_id), &[visit]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(interpreter_of(&fx, visit).await, Some(ceo_id));
    let response: Option<String> =
        sqlx::query_scalar("SELECT interpreter_response FROM appointments WHERE id = $1")
            .bind(visit)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(response.as_deref(), Some("accepted"));

    // Single-appointment endpoint also accepts CEO self-assignment and auto-accepts.
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{second}/assign-interpreter"),
        &ceo_bearer,
        Some(json!({ "interpreter_id": ceo_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let second_response: Option<String> =
        sqlx::query_scalar("SELECT interpreter_response FROM appointments WHERE id = $1")
            .bind(second)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(second_response.as_deref(), Some("accepted"));

    // CEO booked as interpreter can submit a visit report, edit it while
    // pending, and approve it directly; editing after approval is refused.
    let (status, report) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{visit}/report"),
        &ceo_bearer,
        Some(json!({
            "hours": 1.5,
            "report_text": "CEO interpreter visit report",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{report}");
    let report_id = report["id"].as_str().unwrap().to_string();

    let (status, updated_report) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{visit}/report"),
        &ceo_bearer,
        Some(json!({
            "hours": 2.5,
            "report_text": "CEO updated pending visit report",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated_report}");
    assert_eq!(updated_report["id"], report_id);
    let (stored_hours, stored_text): (rust_decimal::Decimal, Option<String>) =
        sqlx::query_as("SELECT hours, report_text FROM interpreter_reports WHERE id = $1::uuid")
            .bind(&report_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(stored_hours, rust_decimal::Decimal::new(25, 1));
    assert_eq!(
        stored_text.as_deref(),
        Some("CEO updated pending visit report")
    );

    let (status, self_approve) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{visit}/report/approve"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{self_approve}");

    let (status, edit_after_approve) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{visit}/report"),
        &ceo_bearer,
        Some(json!({
            "hours": 3.0,
            "report_text": "Cannot edit after approval",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{edit_after_approve}");

    // Team lead can also edit their own pending report, but still cannot
    // self-approve it (4-eyes separation stays enforced for non-CEO roles).
    let (status, body) = assign_batch(&fx, &teamlead_bearer, Some(teamlead_id), &[second]).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, tl_report) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{second}/report"),
        &teamlead_bearer,
        Some(json!({
            "hours": 1.0,
            "report_text": "Teamlead initial report",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tl_report}");
    let tl_report_id = tl_report["id"].as_str().unwrap().to_string();

    let (status, tl_updated) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{second}/report"),
        &teamlead_bearer,
        Some(json!({
            "hours": 1.5,
            "report_text": "Teamlead edited pending report",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{tl_updated}");
    assert_eq!(tl_updated["id"], tl_report_id);

    let (status, tl_self_approve) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{second}/report/approve"),
        &teamlead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{tl_self_approve}");
    assert_eq!(tl_self_approve["code"], "interpreter_report_self_review");

    let (status, approved) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{second}/report/approve"),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{approved}");
}

#[tokio::test]
async fn a_planner_keeps_the_ceo_on_visits_the_ceo_already_holds() {
    let Some(fx) = fixture().await else {
        return;
    };
    let ceo_id = seed_user(&fx.pool, &fx.tag, "ceo").await;
    let ceo_bearer = bearer(ceo_id, "ceo");
    let held = seed_visit(&fx, fx.order_id, "medical", day(3), "09:00", "10:00").await;
    let free = seed_visit(&fx, fx.order_id, "medical", day(3), "11:00", "12:00").await;
    let (status, body) = assign_batch(&fx, &ceo_bearer, Some(ceo_id), &[held]).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The day sheet sends the booked interpreter again: the planner's save
    // of a day the CEO is booked on passes and changes nothing.
    let (status, body) = assign_batch(&fx, &fx.pm, Some(ceo_id), &[held]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(interpreter_of(&fx, held).await, Some(ceo_id));
    let response: Option<String> =
        sqlx::query_scalar("SELECT interpreter_response FROM appointments WHERE id = $1")
            .bind(held)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(response.as_deref(), Some("accepted"));

    // A visit the CEO does not hold is still the CEO's to take: refused by
    // name, and the whole save changes nothing.
    let (status, body) = assign_batch(&fx, &fx.pm, Some(ceo_id), &[held, free]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["failures"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["failures"][0]["code"], "ceo_interpreter_self_only");
    assert_eq!(body["failures"][0]["appointment_id"], json!(free));
    assert_eq!(interpreter_of(&fx, free).await, None);

    // The single-visit endpoint follows the same rule.
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{held}/assign-interpreter"),
        &fx.pm,
        Some(json!({ "interpreter_id": ceo_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{free}/assign-interpreter"),
        &fx.pm,
        Some(json!({ "interpreter_id": ceo_id })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "ceo_interpreter_self_only");
    assert_eq!(interpreter_of(&fx, free).await, None);
}

#[tokio::test]
async fn approval_needs_the_hours_the_reviewer_saw_and_a_reversed_report_is_filed_anew() {
    let Some(fx) = fixture().await else {
        return;
    };
    let teamlead_id = seed_user(&fx.pool, &fx.tag, "teamlead_interpreter").await;
    let teamlead = bearer(teamlead_id, "teamlead_interpreter");
    let visit = seed_visit(&fx, fx.order_id, "medical", day(-1), "09:00", "10:00").await;
    let (status, body) = assign_batch(&fx, &fx.pm, Some(teamlead_id), &[visit]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query("UPDATE appointments SET interpreter_response = 'accepted' WHERE id = $1")
        .bind(visit)
        .execute(&fx.pool)
        .await
        .unwrap();
    let report_path = format!("/api/v1/appointments/{visit}/report");
    let approve_path = format!("/api/v1/appointments/{visit}/report/approve");

    let (status, report) = json_request(
        &fx.app,
        "POST",
        &report_path,
        &teamlead,
        Some(json!({ "hours": 1.0, "report_text": "Synthetic first report" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{report}");
    let first_id = report["id"].as_str().unwrap().to_string();

    // The interpreter corrects the hours while the reviewer still looks at
    // the first ones: the approval of hours nobody saw is refused.
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &report_path,
        &teamlead,
        Some(json!({ "hours": 2.5, "report_text": "Synthetic corrected report" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, stale) = json_request(
        &fx.app,
        "POST",
        &approve_path,
        &fx.pm,
        Some(json!({ "expected_hours": 1.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{stale}");
    assert_eq!(stale["code"], "interpreter_report_changed");
    assert_eq!(stale["hours"], "2.5");
    let pending: String =
        sqlx::query_scalar("SELECT approval_status FROM interpreter_reports WHERE id = $1::uuid")
            .bind(&first_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(pending, "pending");
    let (status, approved) = json_request(
        &fx.app,
        "POST",
        &approve_path,
        &fx.pm,
        Some(json!({ "expected_hours": 2.5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{approved}");

    // The billing of the approved report is reversed: it no longer counts
    // as the visit's report, so the interpreter files a new one.
    sqlx::query(
        r#"UPDATE interpreter_reports
           SET billing_reversed_at = now(),
               billing_reversed_by = $2,
               billing_reversal_reason = 'Synthetic reversal'
           WHERE id = $1::uuid"#,
    )
    .bind(&first_id)
    .bind(fx.pm_id)
    .execute(&fx.pool)
    .await
    .unwrap();
    let (status, second) = json_request(
        &fx.app,
        "POST",
        &report_path,
        &teamlead,
        Some(json!({ "hours": 1.5, "report_text": "Synthetic report after the reversal" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    assert_ne!(second["id"], first_id);
    let (kept_hours, kept_status): (rust_decimal::Decimal, String) = sqlx::query_as(
        "SELECT hours, approval_status FROM interpreter_reports WHERE id = $1::uuid",
    )
    .bind(&first_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    assert_eq!(kept_hours, rust_decimal::Decimal::new(25, 1));
    assert_eq!(kept_status, "approved");
}

/// The suggestions of one visit, by interpreter, in the order the server
/// ranks them.
async fn suggestion_ranks(fx: &Fixture, visit: Uuid) -> Vec<(String, bool)> {
    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/appointments/{visit}/interpreter-suggestions"),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body.as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["interpreter_id"].as_str().unwrap().to_string(),
                item["declined"].as_bool().unwrap(),
            )
        })
        .collect()
}

// QA T2-05: whoever declined the visit is never the recommendation, also
// after the visit went to someone else; taking it back clears the mark.
#[tokio::test]
async fn an_interpreter_who_declined_the_visit_is_ranked_last() {
    let Some(fx) = fixture().await else {
        return;
    };
    let declining = seed_user(&fx.pool, &format!("{}-a", fx.tag), "interpreter").await;
    let other = seed_user(&fx.pool, &format!("{}-b", fx.tag), "interpreter").await;
    // The declining interpreter worked with the patient before: without the
    // decline he would lead the list.
    let earlier = seed_visit(&fx, fx.order_id, "medical", day(-10), "09:00", "10:00").await;
    sqlx::query(
        "UPDATE appointments SET interpreter_id = $2, interpreter_response = 'accepted', status = 'completed' WHERE id = $1",
    )
    .bind(earlier)
    .bind(declining)
    .execute(&fx.pool)
    .await
    .unwrap();
    let visit = seed_visit(&fx, fx.order_id, "medical", day(15), "09:00", "10:00").await;
    let position = |ranks: &[(String, bool)], id: Uuid| {
        ranks
            .iter()
            .position(|(item, _)| *item == id.to_string())
            .unwrap_or_else(|| panic!("{id} missing: {ranks:?}"))
    };
    let ranks = suggestion_ranks(&fx, visit).await;
    assert!(
        position(&ranks, declining) < position(&ranks, other),
        "{ranks:?}"
    );

    // Booked and declined: last, marked.
    sqlx::query(
        "UPDATE appointments SET interpreter_id = $2, interpreter_response = 'declined' WHERE id = $1",
    )
    .bind(visit)
    .bind(declining)
    .execute(&fx.pool)
    .await
    .unwrap();
    let ranks = suggestion_ranks(&fx, visit).await;
    assert_eq!(
        ranks.last().unwrap(),
        &(declining.to_string(), true),
        "{ranks:?}"
    );
    assert!(!ranks[position(&ranks, other)].1);

    // Given to another interpreter since: the logged decline still counts.
    sqlx::query(
        r#"INSERT INTO audit_log (user_id, action, entity_type, entity_id, context)
           VALUES ($1, 'interpreter_response', 'appointment', $2,
                   jsonb_build_object('from', 'pending', 'to', 'declined', 'interpreter_id', $3::text))"#,
    )
    .bind(declining)
    .bind(visit)
    .bind(declining.to_string())
    .execute(&fx.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE appointments SET interpreter_id = $2, interpreter_response = 'pending' WHERE id = $1",
    )
    .bind(visit)
    .bind(other)
    .execute(&fx.pool)
    .await
    .unwrap();
    let ranks = suggestion_ranks(&fx, visit).await;
    assert_eq!(
        ranks.last().unwrap(),
        &(declining.to_string(), true),
        "{ranks:?}"
    );

    // Taking the booking back clears the mark.
    sqlx::query(
        "UPDATE appointments SET interpreter_id = $2, interpreter_response = 'accepted' WHERE id = $1",
    )
    .bind(visit)
    .bind(declining)
    .execute(&fx.pool)
    .await
    .unwrap();
    let ranks = suggestion_ranks(&fx, visit).await;
    assert!(!ranks[position(&ranks, declining)].1, "{ranks:?}");
}
