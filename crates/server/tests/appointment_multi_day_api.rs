//! A visit that ends on a later day than it starts (owner 2026-11-28: an
//! operation with an overnight stay, a hospital stay of several days): the
//! patient, the doctor and the interpreter are taken for the whole span, the
//! lists show it on its later days, and a same-day visit behaves as before.
//! Synthetic data only.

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

async fn seed_patient(pool: &PgPool, tag: &str, created_by: Uuid, manager: Uuid) -> Uuid {
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, 'Synthetic', $2, '1985-03-04', 'diverse', $3)
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("Patient {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(manager)
    .bind(created_by)
    .execute(pool)
    .await
    .unwrap();
    patient_id
}

async fn seed_provider(pool: &PgPool, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, fachbereich, address_country)
           VALUES ($1, 'medical', 'Berlin', 'Chirurgie', 'Germany')
           RETURNING id"#,
    )
    .bind(format!("Clinic {tag}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_doctor(pool: &PgPool, provider_id: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO provider_doctors (provider_id, name, fachbereich)
           VALUES ($1, $2, 'Chirurgie')
           RETURNING id"#,
    )
    .bind(provider_id)
    .bind(format!("Doctor {tag}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

struct Fixture {
    app: axum::Router,
    pool: PgPool,
    admin_id: Uuid,
    pm_id: Uuid,
    pm: String,
    /// The patient of the visit over several days.
    patient: Uuid,
    /// Another patient of the same manager.
    other_patient: Uuid,
    order_id: Uuid,
    provider_id: Uuid,
    doctor_a: Uuid,
    doctor_b: Uuid,
    interpreter: Uuid,
}

async fn fixture() -> Option<Fixture> {
    let tag = format!("span-{}", Uuid::new_v4().simple());
    let ctx = support::suite_context(TEST_SECRET).await?;
    let pool = ctx.pool.clone();
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let patient = seed_patient(&pool, &format!("{tag}-a"), ctx.admin_id, pm_id).await;
    let other_patient = seed_patient(&pool, &format!("{tag}-b"), ctx.admin_id, pm_id).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, needs_description, created_by)
           VALUES ($1, $2, 'Synthetic order with an operation', $3)
           RETURNING id"#,
    )
    .bind(format!("A-SPAN-{tag}"))
    .bind(patient)
    .bind(pm_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_a = seed_doctor(&pool, provider_id, &format!("{tag}-a")).await;
    let doctor_b = seed_doctor(&pool, provider_id, &format!("{tag}-b")).await;
    let interpreter = seed_user(&pool, &tag, "interpreter").await;
    Some(Fixture {
        app: ctx.app,
        pool,
        admin_id: ctx.admin_id,
        pm_id,
        pm: bearer(pm_id, "patient_manager"),
        patient,
        other_patient,
        order_id,
        provider_id,
        doctor_a,
        doctor_b,
        interpreter,
    })
}

/// Days far enough ahead that no other suite books them.
fn day(offset: i64) -> NaiveDate {
    gmed_server::app_time::today() + Duration::days(40 + offset)
}

fn visit_body(
    fx: &Fixture,
    patient: Uuid,
    doctor: Uuid,
    date: NaiveDate,
    end_date: Option<NaiveDate>,
    start: &str,
    end: &str,
) -> Value {
    json!({
        "patient_id": patient,
        "provider_id": fx.provider_id,
        "doctor_id": doctor,
        "appointment_type": "medical",
        "title": format!("Visit {start}"),
        "date": date.to_string(),
        "end_date": end_date.map(|value| value.to_string()),
        "time_start": start,
        "time_end": end,
    })
}

async fn create(fx: &Fixture, body: Value) -> (StatusCode, Value) {
    json_request(&fx.app, "POST", "/api/v1/appointments", &fx.pm, Some(body)).await
}

/// The overnight operation: `day(0)` 20:00 until `day(1)` 10:00 with doctor A
/// and the interpreter.
async fn create_overnight(fx: &Fixture) -> Uuid {
    let mut body = visit_body(
        fx,
        fx.patient,
        fx.doctor_a,
        day(0),
        Some(day(1)),
        "20:00",
        "10:00",
    );
    body["interpreter_id"] = json!(fx.interpreter);
    let (status, created) = create(fx, body).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    Uuid::parse_str(created["id"].as_str().expect("created id")).unwrap()
}

async fn stored_span(pool: &PgPool, id: Uuid) -> (NaiveDate, Option<NaiveDate>, String, String) {
    sqlx::query_as(
        r#"SELECT date, end_date, to_char(time_start, 'HH24:MI'), to_char(time_end, 'HH24:MI')
           FROM appointments WHERE id = $1"#,
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn an_overnight_visit_takes_patient_doctor_and_interpreter_until_it_ends() {
    let Some(fx) = fixture().await else {
        return;
    };
    let overnight = create_overnight(&fx).await;
    assert_eq!(
        stored_span(&fx.pool, overnight).await,
        (
            day(0),
            Some(day(1)),
            "20:00".to_string(),
            "10:00".to_string()
        )
    );

    // The doctor operates until 10:00 of the next day.
    let (status, body) = create(
        &fx,
        visit_body(
            &fx,
            fx.other_patient,
            fx.doctor_a,
            day(1),
            None,
            "08:00",
            "09:00",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["conflicts"]["doctor_conflict_count"], 1);
    assert_eq!(body["conflicts"]["patient_conflict_count"], 0);
    assert_eq!(
        body["conflicts"]["doctor_conflicts"][0]["end_date"],
        json!(day(1).to_string())
    );

    // The interpreter is with that patient the whole night.
    let mut with_interpreter = visit_body(
        &fx,
        fx.other_patient,
        fx.doctor_b,
        day(1),
        None,
        "09:00",
        "09:30",
    );
    with_interpreter["interpreter_id"] = json!(fx.interpreter);
    let (status, body) = create(&fx, with_interpreter).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["conflicts"]["interpreter_conflict_count"], 1);
    assert_eq!(body["conflicts"]["doctor_conflict_count"], 0);

    // The patient cannot see another doctor at 07:00 of the next day.
    let (status, body) = create(
        &fx,
        visit_body(&fx, fx.patient, fx.doctor_b, day(1), None, "07:00", "08:00"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["conflicts"]["patient_conflict_count"], 1);

    // The check before saving says the same.
    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!(
            "/api/v1/appointments/meta/conflicts?patient_id={}&doctor_id={}&date={}&time_start=09:00&time_end=09:30",
            fx.other_patient,
            fx.doctor_a,
            day(1)
        ),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["doctor_conflict_count"], 1);

    // From the minute it ends, and before it starts, the doctor is free.
    for (date, start, end) in [(day(1), "10:00", "11:00"), (day(0), "18:00", "20:00")] {
        let (status, body) = create(
            &fx,
            visit_body(&fx, fx.other_patient, fx.doctor_a, date, None, start, end),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{start}: {body}");
    }

    // The other way round: a visit already stands in the morning the new
    // overnight visit would run into.
    let (status, body) = create(
        &fx,
        visit_body(
            &fx,
            fx.other_patient,
            fx.doctor_b,
            day(3),
            None,
            "08:00",
            "09:00",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = create(
        &fx,
        visit_body(
            &fx,
            fx.patient,
            fx.doctor_b,
            day(2),
            Some(day(3)),
            "22:00",
            "08:30",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["conflicts"]["doctor_conflict_count"], 1);
    // Ending when that visit starts is fine.
    let (status, body) = create(
        &fx,
        visit_body(
            &fx,
            fx.patient,
            fx.doctor_b,
            day(2),
            Some(day(3)),
            "22:00",
            "08:00",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[tokio::test]
async fn the_database_itself_refuses_an_overlap_across_midnight() {
    let Some(fx) = fixture().await else {
        return;
    };
    let insert = |patient: Uuid,
                  doctor: Option<Uuid>,
                  interpreter: Option<Uuid>,
                  date: NaiveDate,
                  end_date: Option<NaiveDate>,
                  start: Option<&'static str>,
                  end: Option<&'static str>| {
        let pool = fx.pool.clone();
        let provider_id = fx.provider_id;
        let created_by = fx.pm_id;
        async move {
            sqlx::query(
                r#"INSERT INTO appointments (patient_id, provider_id, doctor_id, interpreter_id,
                        interpreter_response, appointment_type, title, date, end_date,
                        time_start, time_end, status, created_by)
                   VALUES ($1, $2, $3, $4, CASE WHEN $4::uuid IS NULL THEN NULL ELSE 'accepted' END,
                           'medical', 'Raw row', $5, $6, $7::time, $8::time, 'confirmed', $9)"#,
            )
            .bind(patient)
            .bind(provider_id)
            .bind(doctor)
            .bind(interpreter)
            .bind(date)
            .bind(end_date)
            .bind(start)
            .bind(end)
            .bind(created_by)
            .execute(&pool)
            .await
        }
    };
    let constraint = |result: Result<sqlx::postgres::PgQueryResult, sqlx::Error>| match result {
        Ok(_) => "accepted".to_string(),
        Err(sqlx::Error::Database(error)) => error.constraint().unwrap_or("unnamed").to_string(),
        Err(other) => panic!("unexpected error: {other}"),
    };

    insert(
        fx.patient,
        Some(fx.doctor_a),
        Some(fx.interpreter),
        day(10),
        Some(day(11)),
        Some("20:00"),
        Some("10:00"),
    )
    .await
    .expect("overnight row");

    // Each of the three is taken on the second day.
    assert_eq!(
        constraint(
            insert(
                fx.other_patient,
                Some(fx.doctor_a),
                None,
                day(11),
                None,
                Some("09:00"),
                Some("09:30")
            )
            .await
        ),
        "appointments_doctor_schedule_excl"
    );
    assert_eq!(
        constraint(
            insert(
                fx.other_patient,
                Some(fx.doctor_b),
                Some(fx.interpreter),
                day(11),
                None,
                Some("09:00"),
                Some("09:30")
            )
            .await
        ),
        "appointments_interpreter_schedule_excl"
    );
    assert_eq!(
        constraint(
            insert(
                fx.patient,
                Some(fx.doctor_b),
                None,
                day(11),
                None,
                Some("09:00"),
                Some("09:30")
            )
            .await
        ),
        "appointments_patient_schedule_excl"
    );
    // A visit without times on the second day meets it too.
    assert_eq!(
        constraint(insert(fx.patient, None, None, day(11), None, None, None).await),
        "appointments_patient_schedule_excl"
    );
    // From 10:00 the doctor is free again.
    assert_eq!(
        constraint(
            insert(
                fx.other_patient,
                Some(fx.doctor_a),
                None,
                day(11),
                None,
                Some("10:00"),
                Some("11:00")
            )
            .await
        ),
        "accepted"
    );

    // A stay without times takes every day until its last one.
    insert(
        fx.other_patient,
        Some(fx.doctor_b),
        None,
        day(20),
        Some(day(22)),
        None,
        None,
    )
    .await
    .expect("stay row");
    assert_eq!(
        constraint(
            insert(
                fx.patient,
                Some(fx.doctor_b),
                None,
                day(22),
                None,
                Some("23:00"),
                Some("23:30")
            )
            .await
        ),
        "appointments_doctor_schedule_excl"
    );
    assert_eq!(
        constraint(
            insert(
                fx.patient,
                Some(fx.doctor_b),
                None,
                day(23),
                None,
                Some("00:00"),
                Some("01:00")
            )
            .await
        ),
        "accepted"
    );

    // The stored form: an end date is a later day; on one day the end comes
    // after the start, exactly as before.
    assert_eq!(
        constraint(
            insert(
                fx.patient,
                None,
                None,
                day(30),
                Some(day(30)),
                Some("09:00"),
                Some("10:00")
            )
            .await
        ),
        "appointments_end_date_check"
    );
    assert_eq!(
        constraint(
            insert(
                fx.patient,
                None,
                None,
                day(30),
                Some(day(29)),
                Some("09:00"),
                Some("10:00")
            )
            .await
        ),
        "appointments_end_date_check"
    );
    assert_eq!(
        constraint(
            insert(
                fx.patient,
                None,
                None,
                day(30),
                None,
                Some("20:00"),
                Some("10:00")
            )
            .await
        ),
        "appointments_time_order_check"
    );
    assert_eq!(
        constraint(
            insert(
                fx.patient,
                None,
                None,
                day(30),
                None,
                Some("10:00"),
                Some("10:00")
            )
            .await
        ),
        "appointments_time_order_check"
    );
    assert_eq!(
        constraint(
            insert(
                fx.patient,
                None,
                None,
                day(30),
                Some(day(31)),
                Some("20:00"),
                None
            )
            .await
        ),
        "appointments_time_pair_check"
    );
}

#[tokio::test]
async fn lists_and_the_planning_grid_show_the_visit_on_its_later_days() {
    let Some(fx) = fixture().await else {
        return;
    };
    let overnight = create_overnight(&fx).await;

    // A window that covers only the second day still returns the visit.
    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!(
            "/api/v1/appointments?patient_id={}&date_from={}&date_to={}",
            fx.patient,
            day(1),
            day(1)
        ),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body.as_array().expect("appointment list");
    assert_eq!(items.len(), 1, "{body}");
    assert_eq!(items[0]["id"], json!(overnight));
    assert_eq!(items[0]["date"], json!(day(0).to_string()));
    assert_eq!(items[0]["end_date"], json!(day(1).to_string()));
    assert_eq!(items[0]["time_end"], "10:00");

    // The day after it ended is empty.
    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!(
            "/api/v1/appointments?patient_id={}&date_from={}&date_to={}",
            fx.patient,
            day(2),
            day(2)
        ),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body.as_array().map(Vec::len), Some(0), "{body}");

    // The visit itself.
    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/appointments/{overnight}"),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["end_date"], json!(day(1).to_string()));

    // The grid of the order asks for the second day only.
    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!(
            "/api/v1/orders/{}/appointments/busy?from={}&to={}&doctor_ids={}",
            fx.order_id,
            day(1),
            day(1),
            fx.doctor_a
        ),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let busy = body["items"].as_array().expect("busy items");
    assert_eq!(busy.len(), 1, "{body}");
    assert_eq!(busy[0]["date"], json!(day(0).to_string()));
    assert_eq!(busy[0]["end_date"], json!(day(1).to_string()));
    assert_eq!(busy[0]["time_start"], "20:00");
    assert_eq!(busy[0]["time_end"], "10:00");
}

#[tokio::test]
async fn an_update_keeps_shortens_or_removes_the_later_end() {
    let Some(fx) = fixture().await else {
        return;
    };
    let overnight = create_overnight(&fx).await;
    let update = |body: Value| {
        let app = fx.app.clone();
        let pm = fx.pm.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/appointments/{overnight}/update"),
                &pm,
                Some(body),
            )
            .await
        }
    };
    let base = |date: NaiveDate, start: &str, end: &str| {
        json!({
            "provider_id": fx.provider_id,
            "doctor_id": fx.doctor_a,
            "interpreter_id": fx.interpreter,
            "title": "Operation",
            "date": date.to_string(),
            "time_start": start,
            "time_end": end,
        })
    };

    // A move that does not name the end (a drag in the calendar) keeps the
    // visit's length: a week later it still ends on the next day.
    let (status, body) = update(base(day(7), "20:00", "10:00")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_span(&fx.pool, overnight).await,
        (
            day(7),
            Some(day(8)),
            "20:00".to_string(),
            "10:00".to_string()
        )
    );

    // The form names the end: two nights.
    let mut longer = base(day(7), "20:00", "10:00");
    longer["end_date"] = json!(day(9).to_string());
    let (status, body) = update(longer).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(stored_span(&fx.pool, overnight).await.1, Some(day(9)));

    // An end before the start is refused and changes nothing.
    let mut backwards = base(day(7), "20:00", "10:00");
    backwards["end_date"] = json!(day(6).to_string());
    let (status, body) = update(backwards).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    // An explicit "same day" needs times in order again.
    let mut same_day = base(day(7), "20:00", "10:00");
    same_day["end_date"] = Value::Null;
    let (status, body) = update(same_day).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    // A stable code the UI translates (QA T6-09).
    assert_eq!(body["error"], "appointment_time_inverted", "{body}");
    assert_eq!(stored_span(&fx.pool, overnight).await.1, Some(day(9)));

    let mut same_day = base(day(7), "20:00", "22:00");
    same_day["end_date"] = Value::Null;
    let (status, body) = update(same_day).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_span(&fx.pool, overnight).await,
        (day(7), None, "20:00".to_string(), "22:00".to_string())
    );

    // The visit's own day as the end is the same-day visit, stored without
    // an end date.
    let mut own_day = base(day(7), "20:00", "22:00");
    own_day["end_date"] = json!(day(7).to_string());
    let (status, body) = update(own_day).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(stored_span(&fx.pool, overnight).await.1, None);

    // A same-day visit moved without an end stays a same-day visit.
    let (status, body) = update(base(day(12), "09:00", "10:00")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_span(&fx.pool, overnight).await,
        (day(12), None, "09:00".to_string(), "10:00".to_string())
    );
}

/// QA 2026-11-30 D-6: «Подтверждён» means the clinic confirmed this slot. A
/// confirmed visit moved to another day or time is planned again; an edit
/// that keeps the slot keeps the confirmation.
#[tokio::test]
async fn a_moved_confirmed_visit_is_planned_again() {
    let Some(fx) = fixture().await else {
        return;
    };
    let (status, created) = create(
        &fx,
        visit_body(
            &fx,
            fx.patient,
            fx.doctor_b,
            day(20),
            None,
            "09:00",
            "10:00",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    let confirm = || async {
        sqlx::query("UPDATE appointments SET status = 'confirmed' WHERE id = $1")
            .bind(id)
            .execute(&fx.pool)
            .await
            .unwrap();
    };
    let stored_status = || async {
        sqlx::query_scalar::<_, String>("SELECT status FROM appointments WHERE id = $1")
            .bind(id)
            .fetch_one(&fx.pool)
            .await
            .unwrap()
    };
    let update = |date: NaiveDate, start: &str, end: &str, title: &str| {
        let body = json!({
            "provider_id": fx.provider_id,
            "doctor_id": fx.doctor_b,
            "title": title,
            "date": date.to_string(),
            "time_start": start,
            "time_end": end,
        });
        let app = fx.app.clone();
        let pm = fx.pm.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/appointments/{id}/update"),
                &pm,
                Some(body),
            )
            .await
        }
    };

    confirm().await;
    let (status, body) = update(day(20), "09:00", "10:00", "Kontrolle").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(stored_status().await, "confirmed");

    let (status, body) = update(day(21), "09:00", "10:00", "Kontrolle").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(stored_status().await, "planned");

    confirm().await;
    let (status, body) = update(day(21), "11:00", "12:00", "Kontrolle").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(stored_status().await, "planned");

    // The concierge moving a confirmed non-medical visit: the same rule.
    let concierge = seed_user(&fx.pool, "span-concierge", "concierge").await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(fx.patient)
    .bind(concierge)
    .bind(fx.admin_id)
    .execute(&fx.pool)
    .await
    .unwrap();
    let tour_provider: Uuid = sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, address_country)
           VALUES ('Stadtführung Synthetic', 'non_medical', 'Berlin', 'Germany')
           RETURNING id"#,
    )
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    let tour: Uuid = sqlx::query_scalar(
        r#"INSERT INTO appointments (patient_id, provider_id, appointment_type, title, date,
                                     time_start, time_end, status, created_by)
           VALUES ($1, $2, 'non_medical', 'Stadtführung', $3, '15:00', '17:00', 'confirmed', $4)
           RETURNING id"#,
    )
    .bind(fx.patient)
    .bind(tour_provider)
    .bind(day(22))
    .bind(fx.admin_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{tour}/update"),
        &bearer(concierge, "concierge"),
        Some(json!({
            "provider_id": tour_provider,
            "title": "Stadtführung",
            "date": day(23).to_string(),
            "time_start": "15:00",
            "time_end": "17:00",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let tour_status: String = sqlx::query_scalar("SELECT status FROM appointments WHERE id = $1")
        .bind(tour)
        .fetch_one(&fx.pool)
        .await
        .unwrap();
    assert_eq!(tour_status, "planned");
}

#[tokio::test]
async fn a_visit_over_several_days_does_not_recur() {
    let Some(fx) = fixture().await else {
        return;
    };
    let mut recurring_overnight = visit_body(
        &fx,
        fx.patient,
        fx.doctor_a,
        day(0),
        Some(day(1)),
        "20:00",
        "10:00",
    );
    recurring_overnight["recurrence_frequency"] = json!("weekly");
    recurring_overnight["recurrence_interval"] = json!(1);
    recurring_overnight["recurrence_count"] = json!(3);
    let (status, body) = create(&fx, recurring_overnight).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "appointment_multi_day_recurrence");

    // A weekly series of same-day visits is created as before …
    let mut series = visit_body(&fx, fx.patient, fx.doctor_a, day(0), None, "09:00", "10:00");
    series["recurrence_frequency"] = json!("weekly");
    series["recurrence_interval"] = json!(1);
    series["recurrence_count"] = json!(3);
    let (status, body) = create(&fx, series).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let first = body["id"].as_str().expect("series id").to_string();
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM appointments WHERE recurrence_series_id = $1")
            .bind(Uuid::parse_str(&first).unwrap())
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(count, 3);

    // … and none of its visits can be stretched over midnight.
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{first}/update"),
        &fx.pm,
        Some(json!({
            "provider_id": fx.provider_id,
            "doctor_id": fx.doctor_a,
            "title": "Visit 09:00",
            "date": day(0).to_string(),
            "end_date": day(1).to_string(),
            "time_start": "20:00",
            "time_end": "10:00",
            "recurrence_scope": "single",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "appointment_multi_day_recurrence");
}

#[tokio::test]
async fn a_visit_is_completed_from_its_last_day_on() {
    let Some(fx) = fixture().await else {
        return;
    };
    let today = gmed_server::app_time::today();
    // Started yesterday, ends tomorrow: still running.
    let running: Uuid = sqlx::query_scalar(
        r#"INSERT INTO appointments (patient_id, provider_id, doctor_id, appointment_type, title,
                date, end_date, time_start, time_end, status, created_by)
           VALUES ($1, $2, $3, 'medical', 'Stay', $4, $5, '08:00', '12:00', 'confirmed', $6)
           RETURNING id"#,
    )
    .bind(fx.patient)
    .bind(fx.provider_id)
    .bind(fx.doctor_a)
    .bind(today - Duration::days(1))
    .bind(today + Duration::days(1))
    .bind(fx.admin_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();

    let complete = || {
        let app = fx.app.clone();
        let pm = fx.pm.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/appointments/{running}/status"),
                &pm,
                Some(json!({ "status": "completed" })),
            )
            .await
        }
    };
    let (status, body) = complete().await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "appointment_completion_before_date");
    assert_eq!(
        body["appointment_date"],
        json!((today + Duration::days(1)).to_string())
    );

    // It is not a past visit that somebody forgot to close either.
    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!(
            "/api/v1/appointments/meta/attention?patient_id={}",
            fx.patient
        ),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        !body.to_string().contains(&running.to_string()),
        "a running visit is not overdue: {body}"
    );

    // On its last day it can be completed.
    sqlx::query("UPDATE appointments SET end_date = $2 WHERE id = $1")
        .bind(running)
        .bind(today)
        .execute(&fx.pool)
        .await
        .unwrap();
    let (status, body) = complete().await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn the_grid_plans_a_visit_over_midnight_and_keeps_it_as_a_draft() {
    let Some(fx) = fixture().await else {
        return;
    };
    let item =
        |doctor: Uuid, date: NaiveDate, end_date: Option<NaiveDate>, start: &str, end: &str| {
            json!({
                "provider_id": fx.provider_id,
                "doctor_id": doctor,
                "title": format!("Grid {start}"),
                "date": date.to_string(),
                "end_date": end_date.map(|value| value.to_string()),
                "time_start": start,
                "time_end": end,
            })
        };
    let batch = |dry_run: bool, items: Vec<Value>| {
        let app = fx.app.clone();
        let pm = fx.pm.clone();
        let path = format!("/api/v1/orders/{}/appointments/batch", fx.order_id);
        async move {
            json_request(
                &app,
                "POST",
                &path,
                &pm,
                Some(json!({ "dry_run": dry_run, "items": items })),
            )
            .await
        }
    };

    // Inside one batch the operation and a visit of the next morning overlap.
    let overnight = item(fx.doctor_a, day(0), Some(day(1)), "20:00", "10:00");
    let (status, body) = batch(
        true,
        vec![
            overnight.clone(),
            item(fx.doctor_b, day(1), None, "09:00", "09:30"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], false, "{body}");
    assert_eq!(body["failures"][0]["code"], "batch_overlap");

    // Without the end date the same times are no valid visit.
    let (status, body) = batch(
        true,
        vec![item(fx.doctor_a, day(0), None, "20:00", "10:00")],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["failures"][0]["code"], "invalid", "{body}");

    let (status, body) = batch(
        false,
        vec![overnight, item(fx.doctor_b, day(1), None, "10:00", "10:30")],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let created = Uuid::parse_str(body["created"][0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(
        stored_span(&fx.pool, created).await,
        (
            day(0),
            Some(day(1)),
            "20:00".to_string(),
            "10:00".to_string()
        )
    );

    // A draft of a lead's order carries the same span.
    let drafts_path = format!("/api/v1/orders/{}/visit-drafts", fx.order_id);
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &drafts_path,
        &fx.pm,
        Some(json!({ "items": [
            item(fx.doctor_a, day(5), Some(day(6)), "20:00", "10:00"),
            item(fx.doctor_b, day(5), None, "09:00", "10:00"),
        ] })),
    )
    .await;
    assert!(status.is_success(), "{status}: {body}");
    let (status, body) = json_request(&fx.app, "GET", &drafts_path, &fx.pm, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let drafts = body["items"].as_array().expect("draft items");
    assert_eq!(drafts.len(), 2, "{body}");
    assert_eq!(drafts[0]["end_date"], json!(day(6).to_string()));
    assert_eq!(drafts[0]["time_end"], "10:00");
    assert_eq!(drafts[1]["end_date"], Value::Null);
}

#[tokio::test]
async fn an_interpreter_on_the_overnight_visit_is_suggested_as_busy_until_it_ends() {
    use gmed_server::services::interpreter_suggestions::load_appointment_interpreter_suggestions;

    let Some(fx) = fixture().await else {
        return;
    };
    create_overnight(&fx).await;
    let busy_for = |start: &'static str, end: &'static str| {
        let pool = fx.pool.clone();
        let (patient, provider, doctor, created_by, interpreter) = (
            fx.other_patient,
            fx.provider_id,
            fx.doctor_b,
            fx.pm_id,
            fx.interpreter,
        );
        async move {
            let visit: Uuid = sqlx::query_scalar(
                r#"INSERT INTO appointments (patient_id, provider_id, doctor_id, appointment_type,
                        title, date, time_start, time_end, status, created_by)
                   VALUES ($1, $2, $3, 'medical', 'Needs an interpreter', $4, $5::time, $6::time,
                           'planned', $7)
                   RETURNING id"#,
            )
            .bind(patient)
            .bind(provider)
            .bind(doctor)
            .bind(day(1))
            .bind(start)
            .bind(end)
            .bind(created_by)
            .fetch_one(&pool)
            .await
            .unwrap();
            load_appointment_interpreter_suggestions(&pool, visit)
                .await
                .unwrap()
                .into_iter()
                .find(|item| item.interpreter_id == interpreter)
                .map(|item| item.is_busy)
        }
    };

    // At 09:00 of the second day the interpreter is still with the operation.
    assert_eq!(busy_for("09:00", "09:30").await, Some(true));
    // From 10:00, when it ends, the interpreter is free.
    assert_eq!(busy_for("10:00", "10:30").await, Some(false));
}

/// Client list 2026-12-10: «All Day Termine eintragen (z.B. Stationärer
/// Aufenthalt vom 10.12.26 bis 12.12.26. Mit Provider. Ohne Arzt)». An
/// all-day visit has no times, needs no doctor and is the frame of the
/// patient's other visits of those days; a visit without times and without
/// the mark still takes its day.
#[tokio::test]
async fn an_all_day_stay_with_a_provider_and_no_doctor_frames_the_patients_visits() {
    let Some(fx) = fixture().await else {
        return;
    };
    let stay_body = |date: NaiveDate, end_date: NaiveDate| {
        json!({
            "patient_id": fx.patient,
            "provider_id": fx.provider_id,
            "appointment_type": "medical",
            "title": "Stationärer Aufenthalt",
            "date": date.to_string(),
            "end_date": end_date.to_string(),
            "all_day": true,
        })
    };
    let all_day_of = |id: Uuid| {
        let pool = fx.pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>("SELECT all_day FROM appointments WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };

    let (status, stay) = create(&fx, stay_body(day(60), day(62))).await;
    assert_eq!(status, StatusCode::CREATED, "{stay}");
    let stay_id = Uuid::parse_str(stay["id"].as_str().unwrap()).unwrap();
    assert!(all_day_of(stay_id).await);
    let (stored_date, stored_end, _, _) = sqlx::query_as::<
        _,
        (NaiveDate, Option<NaiveDate>, Option<String>, Option<String>),
    >(
        "SELECT date, end_date, time_start::text, time_end::text FROM appointments WHERE id = $1",
    )
    .bind(stay_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    assert_eq!((stored_date, stored_end), (day(60), Some(day(62))));

    // An examination during the stay.
    let (status, body) = create(
        &fx,
        visit_body(
            &fx,
            fx.patient,
            fx.doctor_a,
            day(61),
            None,
            "10:00",
            "11:00",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // A visit without times and without the mark still takes its whole day.
    let (status, body) = create(
        &fx,
        json!({
            "patient_id": fx.patient,
            "provider_id": fx.provider_id,
            "appointment_type": "medical",
            "title": "Date only",
            "date": day(61).to_string(),
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // The other way round: a stay laid over a visit that is already there.
    let (status, body) = create(
        &fx,
        visit_body(
            &fx,
            fx.patient,
            fx.doctor_b,
            day(70),
            None,
            "09:00",
            "10:00",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = create(&fx, stay_body(day(69), day(71))).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // An all-day visit has no times and does not repeat.
    let mut timed = stay_body(day(80), day(81));
    timed["time_start"] = json!("08:00");
    timed["time_end"] = json!("09:00");
    let (status, body) = create(&fx, timed).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "appointment_all_day_with_times", "{body}");
    let mut repeating = stay_body(day(80), day(81));
    repeating["end_date"] = Value::Null;
    repeating["recurrence_frequency"] = json!("weekly");
    repeating["recurrence_interval"] = json!(1);
    repeating["recurrence_count"] = json!(3);
    let (status, body) = create(&fx, repeating).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "appointment_all_day_recurrence", "{body}");

    // A stay dragged into the time grid gets times and loses the mark.
    let (status, single) = create(&fx, stay_body(day(90), day(91))).await;
    assert_eq!(status, StatusCode::CREATED, "{single}");
    let single_id = Uuid::parse_str(single["id"].as_str().unwrap()).unwrap();
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/appointments/{single_id}/update"),
        &fx.pm,
        Some(json!({
            "provider_id": fx.provider_id,
            "title": "Stationärer Aufenthalt",
            "date": day(90).to_string(),
            "time_start": "08:00",
            "time_end": "12:00",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!all_day_of(single_id).await);

    // The detail answers the mark.
    let (status, detail) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/appointments/{stay_id}"),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["all_day"], true, "{detail}");
}
