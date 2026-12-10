//! Patients' birthdays for staff (owner request 2026-12-10): the daily bell
//! notice (once per patient and day, the responsible staff only, 29 February
//! on 28 February), the header count and the list filter `?birthday=today`.

use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::{Datelike, NaiveDate};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
use gmed_server::services::patient_birthdays;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

fn bearer(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

async fn get_json(app: &axum::Router, path: &str, bearer: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("GET")
        .uri(path)
        .header("Authorization", bearer)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (email, password_hash, name, role) VALUES ($1, 'x', $2, $3) RETURNING id",
    )
    .bind(format!("{tag}-{role}-{}@example.com", Uuid::new_v4().simple()))
    .bind(format!("{role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(
    pool: &PgPool,
    created_by: Uuid,
    tag: &str,
    first_name: &str,
    birth_date: NaiveDate,
    lifecycle_status: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients
               (patient_id, first_name, last_name, birth_date, gender, created_by, lifecycle_status)
           VALUES ($1, $2, 'Geburtstag', $3, 'diverse', $4, $5) RETURNING id"#,
    )
    .bind(format!("PT-{tag}-{first_name}"))
    .bind(first_name)
    .bind(birth_date)
    .bind(created_by)
    .bind(lifecycle_status)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn assign(pool: &PgPool, patient_id: Uuid, user_id: Uuid, by: Uuid, source: Option<&str>) {
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by, source)
           VALUES ($1, $2, $3, COALESCE($4, 'manual'))"#,
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(by)
    .bind(source)
    .execute(pool)
    .await
    .unwrap();
}

async fn birthday_notices(pool: &PgPool, user_id: Uuid, patient_id: Uuid) -> Vec<Value> {
    sqlx::query_scalar(
        r#"SELECT params FROM user_notifications
           WHERE user_id = $1 AND kind = 'patient_birthday' AND entity_id = $2"#,
    )
    .bind(user_id)
    .bind(patient_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

fn day(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
}

#[tokio::test]
async fn birthday_notice_once_per_day_to_responsible_staff() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = ctx.pool.clone();
    let tag = Uuid::new_v4().simple().to_string()[..10].to_string();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let other_manager = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter = seed_user(&pool, &tag, "interpreter").await;
    let assistant = seed_user(&pool, &tag, "ceo_assistant").await;
    let billing = seed_user(&pool, &tag, "billing").await;
    let parent = seed_user(&pool, &tag, "patient").await;

    // A child born on 15 March 2019 (a minor is a patient too).
    let child = seed_patient(
        &pool,
        ctx.admin_id,
        &tag,
        "Kind",
        day("2019-03-15"),
        "active",
    )
    .await;
    assign(&pool, child, manager, ctx.admin_id, None).await;
    assign(&pool, child, interpreter, ctx.admin_id, None).await;
    assign(&pool, child, parent, ctx.admin_id, Some("lead_guardian")).await;
    let prospective = seed_patient(
        &pool,
        ctx.admin_id,
        &tag,
        "Interessent",
        day("1990-03-15"),
        "prospective",
    )
    .await;
    assign(&pool, prospective, manager, ctx.admin_id, None).await;

    let birthday = day("2031-03-15");
    let report = patient_birthdays::run_on(&ctx.state, birthday)
        .await
        .unwrap();
    assert!(report.patients >= 1);
    let notices = birthday_notices(&pool, manager, child).await;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["age"], 12);
    assert_eq!(notices[0]["patient_name"], "Kind Geburtstag");
    assert_eq!(birthday_notices(&pool, ctx.admin_id, child).await.len(), 1);
    assert_eq!(birthday_notices(&pool, assistant, child).await.len(), 1);
    assert_eq!(birthday_notices(&pool, interpreter, child).await.len(), 1);
    // Not responsible, not staff, or a prospective record: nothing.
    assert!(
        birthday_notices(&pool, other_manager, child)
            .await
            .is_empty()
    );
    assert!(birthday_notices(&pool, billing, child).await.is_empty());
    assert!(birthday_notices(&pool, parent, child).await.is_empty());
    assert!(
        birthday_notices(&pool, manager, prospective)
            .await
            .is_empty()
    );

    // A restart or a second run the same day sends nothing again.
    patient_birthdays::run_on(&ctx.state, birthday)
        .await
        .unwrap();
    assert_eq!(birthday_notices(&pool, manager, child).await.len(), 1);
    // Not on another day.
    patient_birthdays::run_on(&ctx.state, day("2031-03-16"))
        .await
        .unwrap();
    assert_eq!(birthday_notices(&pool, manager, child).await.len(), 1);

    // Born on 29 February: on 28 February in a year without it, not in a leap year.
    let leap = seed_patient(
        &pool,
        ctx.admin_id,
        &tag,
        "Schalttag",
        day("2024-02-29"),
        "active",
    )
    .await;
    assign(&pool, leap, manager, ctx.admin_id, None).await;
    patient_birthdays::run_on(&ctx.state, day("2028-02-28"))
        .await
        .unwrap();
    assert!(birthday_notices(&pool, manager, leap).await.is_empty());
    patient_birthdays::run_on(&ctx.state, day("2027-02-28"))
        .await
        .unwrap();
    let leap_notices = birthday_notices(&pool, manager, leap).await;
    assert_eq!(leap_notices.len(), 1);
    assert_eq!(leap_notices[0]["age"], 3);
}

#[tokio::test]
async fn birthday_count_and_list_filter_follow_patient_access() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let pool = ctx.pool.clone();
    let tag = Uuid::new_v4().simple().to_string()[..10].to_string();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let today = gmed_server::app_time::today();
    // Born 32 years before today (a leap year apart, so 29 February works too).
    let birth = NaiveDate::from_ymd_opt(today.year() - 32, today.month(), today.day()).unwrap();
    let not_today = birth.pred_opt().unwrap();

    let own = seed_patient(&pool, ctx.admin_id, &tag, "Heute", birth, "active").await;
    assign(&pool, own, manager, ctx.admin_id, None).await;
    let other_day = seed_patient(&pool, ctx.admin_id, &tag, "Gestern", not_today, "active").await;
    assign(&pool, other_day, manager, ctx.admin_id, None).await;
    let foreign = seed_patient(&pool, ctx.admin_id, &tag, "Fremd", birth, "active").await;
    let inactive = seed_patient(&pool, ctx.admin_id, &tag, "Inaktiv", birth, "active").await;
    sqlx::query("UPDATE patients SET is_active = false WHERE id = $1")
        .bind(inactive)
        .execute(&pool)
        .await
        .unwrap();
    assign(&pool, inactive, manager, ctx.admin_id, None).await;

    // The manager sees only the own patient with a birthday today.
    let manager_token = bearer(manager, "patient_manager");
    let (status, body) =
        get_json(&ctx.app, "/api/v1/patients/birthdays/today", &manager_token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"], 1);
    assert_eq!(body["date"], today.to_string());
    let (status, list) = get_json(
        &ctx.app,
        "/api/v1/patients?active_only=true&birthday=today",
        &manager_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let ids: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|patient| patient["id"].as_str())
        .collect();
    assert_eq!(ids, vec![own.to_string().as_str()]);

    // The CEO sees every active patient, the count equals the filtered list.
    let ceo = bearer(ctx.admin_id, "ceo");
    let (_, body) = get_json(&ctx.app, "/api/v1/patients/birthdays/today", &ceo).await;
    let (_, list) = get_json(&ctx.app, "/api/v1/patients?birthday=today", &ceo).await;
    let ceo_ids: Vec<String> = list
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|patient| patient["id"].as_str().map(str::to_string))
        .collect();
    assert_eq!(body["count"].as_u64().unwrap() as usize, ceo_ids.len());
    assert!(ceo_ids.contains(&own.to_string()));
    assert!(ceo_ids.contains(&foreign.to_string()));
    assert!(!ceo_ids.contains(&other_day.to_string()));
    assert!(!ceo_ids.contains(&inactive.to_string()));

    let (status, _) = get_json(&ctx.app, "/api/v1/patients?birthday=tomorrow", &ceo).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}
