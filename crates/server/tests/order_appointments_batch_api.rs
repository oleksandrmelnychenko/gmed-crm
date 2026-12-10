//! Several visits of an order created in one action from the planning grid
//! (planning stage 6) and the busy time the grid shows. Synthetic data only.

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
    .bind(format!("A-GRID-{tag}"))
    .bind(patient_id)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_provider(pool: &PgPool, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, fachbereich, address_country)
           VALUES ($1, 'medical', 'Berlin', 'Kardiologie', 'Germany')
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
           VALUES ($1, $2, 'Kardiologie')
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
    tag: String,
    patient_id: Uuid,
    order_id: Uuid,
    pm_id: Uuid,
    pm: String,
    provider_id: Uuid,
    doctor_a: Uuid,
    doctor_b: Uuid,
}

async fn fixture() -> Option<Fixture> {
    let tag = format!("grid-{}", Uuid::new_v4().simple());
    let ctx = support::suite_context(TEST_SECRET).await?;
    let pool = ctx.pool.clone();
    let patient_id = seed_patient(&pool, &tag, ctx.admin_id).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(pm_id)
    .bind(ctx.admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let order_id = seed_order(&pool, &tag, patient_id, pm_id).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_a = seed_doctor(&pool, provider_id, &format!("{tag}-a")).await;
    let doctor_b = seed_doctor(&pool, provider_id, &format!("{tag}-b")).await;
    Some(Fixture {
        app: ctx.app,
        pool,
        tag,
        patient_id,
        order_id,
        pm_id,
        pm: bearer(pm_id, "patient_manager"),
        provider_id,
        doctor_a,
        doctor_b,
    })
}

fn day(offset: i64) -> NaiveDate {
    gmed_server::app_time::today() + Duration::days(offset)
}

fn visit(fx: &Fixture, doctor: Uuid, date: NaiveDate, start: &str, end: &str) -> Value {
    json!({
        "provider_id": fx.provider_id,
        "doctor_id": doctor,
        "title": format!("Visit {start}"),
        "date": date.to_string(),
        "time_start": start,
        "time_end": end,
    })
}

async fn post_batch(
    fx: &Fixture,
    bearer: &str,
    dry_run: bool,
    items: Vec<Value>,
) -> (StatusCode, Value) {
    json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/orders/{}/appointments/batch", fx.order_id),
        bearer,
        Some(json!({ "dry_run": dry_run, "items": items })),
    )
    .await
}

async fn order_visit_count(fx: &Fixture) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM appointments WHERE order_id = $1")
        .bind(fx.order_id)
        .fetch_one(&fx.pool)
        .await
        .unwrap()
}

/// A visit of another patient with the given doctor.
async fn seed_foreign_booking(fx: &Fixture, doctor: Uuid, date: NaiveDate, start: &str, end: &str) {
    let other = seed_patient(&fx.pool, &format!("{}-other-{start}", fx.tag), fx.pm_id).await;
    sqlx::query(
        r#"INSERT INTO appointments (patient_id, provider_id, doctor_id, appointment_type, title,
                date, time_start, time_end, status, created_by)
           VALUES ($1, $2, $3, 'medical', 'Secret foreign title', $4, $5::time, $6::time, 'confirmed', $7)"#,
    )
    .bind(other)
    .bind(fx.provider_id)
    .bind(doctor)
    .bind(date)
    .bind(start)
    .bind(end)
    .bind(fx.pm_id)
    .execute(&fx.pool)
    .await
    .unwrap();
}

fn failure_codes(body: &Value) -> Vec<(u64, String)> {
    let mut codes: Vec<(u64, String)> = body["failures"]
        .as_array()
        .unwrap_or_else(|| panic!("failures missing: {body}"))
        .iter()
        .map(|item| {
            (
                item["index"].as_u64().unwrap(),
                item["code"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    codes.sort();
    codes
}

#[tokio::test]
async fn dry_run_lists_batch_and_existing_conflicts_and_writes_nothing() {
    let Some(fx) = fixture().await else {
        return;
    };
    seed_foreign_booking(&fx, fx.doctor_b, day(10), "14:00", "15:00").await;
    let items = vec![
        visit(&fx, fx.doctor_a, day(10), "09:00", "10:00"),
        // The patient cannot be at two doctors at 09:30.
        visit(&fx, fx.doctor_b, day(10), "09:30", "10:30"),
        // Doctor B sees another patient at 14:00.
        visit(&fx, fx.doctor_b, day(10), "14:30", "15:00"),
    ];

    let (status, body) = post_batch(&fx, &fx.pm, true, items.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], false);
    assert_eq!(
        failure_codes(&body),
        vec![
            (0, "batch_overlap".to_string()),
            (1, "batch_overlap".to_string())
        ]
    );
    assert_eq!(body["failures"][0]["scopes"], json!(["patient"]));

    // Without the in-batch overlap the existing booking is reported.
    let (status, body) =
        post_batch(&fx, &fx.pm, true, vec![items[0].clone(), items[2].clone()]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(failure_codes(&body), vec![(1, "conflict".to_string())]);
    assert_eq!(body["failures"][0]["conflicts"]["doctor_conflict_count"], 1);
    assert_eq!(order_visit_count(&fx).await, 0);

    // A real run is refused the same way, all or nothing.
    let (status, body) =
        post_batch(&fx, &fx.pm, false, vec![items[0].clone(), items[2].clone()]).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(order_visit_count(&fx).await, 0);

    // A clean plan passes the dry run and still writes nothing.
    let (status, body) = post_batch(&fx, &fx.pm, true, vec![items[0].clone()]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true);
    assert_eq!(order_visit_count(&fx).await, 0);
}

#[tokio::test]
async fn batch_creates_unreleased_visits_with_audit_and_one_interpreter_notice() {
    let Some(fx) = fixture().await else {
        return;
    };
    let interpreter = seed_user(&fx.pool, &fx.tag, "interpreter").await;
    let mut first = visit(&fx, fx.doctor_a, day(11), "09:00", "10:00");
    first["interpreter_id"] = json!(interpreter);
    let mut second = visit(&fx, fx.doctor_b, day(11), "11:00", "11:30");
    second["interpreter_id"] = json!(interpreter);
    let mut third = visit(&fx, fx.doctor_a, day(12), "08:00", "09:00");
    third["interpreter_needed"] = json!(false);
    third["patient_plan_text"] = json!("  Blutabnahme nüchtern  ");
    third["patient_preparation_note"] = json!("Bitte nicht frühstücken!");

    let (status, body) = post_batch(&fx, &fx.pm, false, vec![first, second, third]).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let ids: Vec<Uuid> = body["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| Uuid::parse_str(item["id"].as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(ids.len(), 3);

    type CreatedRow = (
        Option<chrono::DateTime<chrono::Utc>>,
        Option<Uuid>,
        Option<bool>,
        Option<String>,
        String,
    );
    let rows: Vec<CreatedRow> =
        sqlx::query_as(
            r#"SELECT portal_released_at, interpreter_id, interpreter_needed, interpreter_response, appointment_type
               FROM appointments WHERE id = ANY($1) ORDER BY date, time_start"#,
        )
        .bind(&ids)
        .fetch_all(&fx.pool)
        .await
        .unwrap();
    // The plan waits for its release to the portal.
    assert!(rows.iter().all(|row| row.0.is_none() && row.4 == "medical"));
    assert_eq!(rows[0].1, Some(interpreter));
    assert_eq!(rows[0].2, Some(true));
    assert_eq!(rows[0].3.as_deref(), Some("pending"));
    assert_eq!(rows[2].1, None);
    assert_eq!(rows[2].2, Some(false));
    let texts: (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT patient_plan_text, patient_preparation_note FROM appointments WHERE id = $1",
    )
    .bind(ids[2])
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    assert_eq!(texts.0.as_deref(), Some("Blutabnahme nüchtern"));
    assert_eq!(texts.1.as_deref(), Some("Bitte nicht frühstücken!"));

    let audit_rows: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM audit_log
           WHERE action = 'create_appointment' AND entity_type = 'appointment'
             AND entity_id = ANY($1) AND context ->> 'batch' = 'true'"#,
    )
    .bind(&ids)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    assert_eq!(audit_rows, 3);

    let notices: Vec<String> = sqlx::query_scalar(
        r#"SELECT body FROM user_notifications
           WHERE user_id = $1 AND kind = 'interpreter_booking_assigned'"#,
    )
    .bind(interpreter)
    .fetch_all(&fx.pool)
    .await
    .unwrap();
    assert_eq!(notices.len(), 1, "{notices:?}");
    let notice: Value = serde_json::from_str(&notices[0]).unwrap();
    assert_eq!(notice["batch_count"], 2);
}

#[tokio::test]
async fn busy_time_hides_other_patients_and_only_planners_may_batch() {
    let Some(fx) = fixture().await else {
        return;
    };
    seed_foreign_booking(&fx, fx.doctor_a, day(13), "10:00", "11:00").await;
    let (status, body) = post_batch(
        &fx,
        &fx.pm,
        false,
        vec![visit(&fx, fx.doctor_b, day(13), "08:00", "09:00")],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!(
            "/api/v1/orders/{}/appointments/busy?from={}&to={}&doctor_ids={}",
            fx.order_id,
            day(13),
            day(14),
            fx.doctor_a
        ),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{body}");
    assert_eq!(items[0]["scopes"], json!(["patient"]));
    assert_eq!(items[0]["title"], "Visit 08:00");
    assert_eq!(items[0]["same_order"], true);
    assert!(
        items[0]["doctor_name"]
            .as_str()
            .unwrap()
            .starts_with("Doctor"),
        "{body}"
    );
    assert!(
        items[0]["provider_name"]
            .as_str()
            .unwrap()
            .starts_with("Clinic"),
        "{body}"
    );
    assert!(
        items[1]["doctor_name"].is_null() && items[1]["provider_name"].is_null(),
        "{body}"
    );
    assert_eq!(items[1]["scopes"], json!(["doctor"]));
    assert!(items[1]["title"].is_null(), "{body}");
    assert!(items[1]["id"].is_null(), "{body}");
    assert!(!body.to_string().contains("Secret foreign title"));

    // An interpreter cannot plan; a PM without the patient cannot either.
    let interpreter = seed_user(&fx.pool, &fx.tag, "interpreter").await;
    let (status, _) = post_batch(
        &fx,
        &bearer(interpreter, "interpreter"),
        true,
        vec![visit(&fx, fx.doctor_b, day(14), "08:00", "09:00")],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let stranger = seed_user(&fx.pool, &format!("{}-x", fx.tag), "patient_manager").await;
    let (status, _) = post_batch(
        &fx,
        &bearer(stranger, "patient_manager"),
        true,
        vec![visit(&fx, fx.doctor_b, day(14), "08:00", "09:00")],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let _ = fx.patient_id;
}

#[tokio::test]
async fn invalid_items_are_listed_by_index() {
    let Some(fx) = fixture().await else {
        return;
    };
    let other_provider = seed_provider(&fx.pool, &format!("{}-p2", fx.tag)).await;
    let mut wrong_doctor = visit(&fx, fx.doctor_a, day(15), "09:00", "10:00");
    wrong_doctor["provider_id"] = json!(other_provider);
    let inverted = visit(&fx, fx.doctor_b, day(15), "12:00", "11:00");
    let no_title = json!({
        "provider_id": fx.provider_id,
        "title": " ",
        "date": day(15).to_string(),
        "time_start": "13:00",
        "time_end": "14:00",
    });
    let (status, body) =
        post_batch(&fx, &fx.pm, false, vec![wrong_doctor, inverted, no_title]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        failure_codes(&body),
        vec![
            (0, "invalid".to_string()),
            (1, "invalid".to_string()),
            (2, "invalid".to_string())
        ]
    );
    assert_eq!(order_visit_count(&fx).await, 0);
}

// «После приёмов» (planning stage 7): clinic invoices sorted under visits and
// the interpreter's hours in the order pipeline.

async fn seed_order_visit(fx: &Fixture, date: NaiveDate, start: &str, end: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO appointments (patient_id, order_id, provider_id, doctor_id, appointment_type,
                title, date, time_start, time_end, status, created_by)
           VALUES ($1, $2, $3, $4, 'medical', $5, $6, $7::time, $8::time, 'completed', $9)
           RETURNING id"#,
    )
    .bind(fx.patient_id)
    .bind(fx.order_id)
    .bind(fx.provider_id)
    .bind(fx.doctor_a)
    .bind(format!("Visit {start}"))
    .bind(date)
    .bind(start)
    .bind(end)
    .bind(fx.pm_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap()
}

async fn seed_clinic_invoice(fx: &Fixture, order_id: Uuid, number: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, provider_id, external_invoice_number,
               amount_net, amount_vat, amount_gross, currency, status, created_by
           ) VALUES ($1, $2, $3, $4, 480, 0, 480, 'EUR', 'received', $5)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(fx.patient_id)
    .bind(fx.provider_id)
    .bind(number)
    .bind(fx.pm_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap()
}

async fn visit_invoices(fx: &Fixture, bearer: &str) -> (StatusCode, Value) {
    json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/orders/{}/visit-invoices", fx.order_id),
        bearer,
        None,
    )
    .await
}

async fn set_links(
    fx: &Fixture,
    bearer: &str,
    invoice: Uuid,
    visits: &[Uuid],
) -> (StatusCode, Value) {
    json_request(
        &fx.app,
        "POST",
        &format!(
            "/api/v1/orders/{}/external-invoices/{invoice}/appointments",
            fx.order_id
        ),
        bearer,
        Some(json!({ "appointment_ids": visits })),
    )
    .await
}

#[tokio::test]
async fn clinic_invoice_covers_several_visits_optionally_with_audit() {
    let Some(fx) = fixture().await else {
        return;
    };
    let first = seed_order_visit(&fx, day(-3), "09:00", "10:00").await;
    let second = seed_order_visit(&fx, day(-3), "11:00", "12:00").await;
    let invoice = seed_clinic_invoice(&fx, fx.order_id, &format!("RE-{}", fx.tag)).await;

    // Without a link the invoice stays with the order.
    let (status, body) = visit_invoices(&fx, &fx.pm).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"][0]["appointment_ids"], json!([]));

    let (status, body) = set_links(&fx, &fx.pm, invoice, &[first, second, first]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = visit_invoices(&fx, &fx.pm).await;
    let mut expected = vec![first.to_string(), second.to_string()];
    expected.sort();
    assert_eq!(body["items"][0]["appointment_ids"], json!(expected));

    // Replacing the set removes one link; each change has its audit row.
    let (status, _) = set_links(&fx, &fx.pm, invoice, &[second]).await;
    assert_eq!(status, StatusCode::OK);
    let audit: Vec<String> = sqlx::query_scalar(
        r#"SELECT action FROM audit_log
           WHERE entity_type = 'external_invoice' AND entity_id = $1
           ORDER BY created_at, action"#,
    )
    .bind(invoice)
    .fetch_all(&fx.pool)
    .await
    .unwrap();
    assert_eq!(
        audit
            .iter()
            .filter(|a| *a == "link_external_invoice_appointment")
            .count(),
        2
    );
    assert_eq!(
        audit
            .iter()
            .filter(|a| *a == "unlink_external_invoice_appointment")
            .count(),
        1
    );

    // A visit of another order is refused and nothing changes.
    let other_order =
        seed_order(&fx.pool, &format!("{}-o2", fx.tag), fx.patient_id, fx.pm_id).await;
    let foreign: Uuid = sqlx::query_scalar(
        r#"INSERT INTO appointments (patient_id, order_id, appointment_type, title, date, status, created_by)
           VALUES ($1, $2, 'medical', 'Foreign', $3, 'completed', $4) RETURNING id"#,
    )
    .bind(fx.patient_id)
    .bind(other_order)
    .bind(day(-2))
    .bind(fx.pm_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    let (status, _) = set_links(&fx, &fx.pm, invoice, &[second, foreign]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, body) = visit_invoices(&fx, &fx.pm).await;
    assert_eq!(
        body["items"][0]["appointment_ids"],
        json!([second.to_string()])
    );

    // An interpreter neither reads nor sorts the order's invoices.
    let interpreter = seed_user(&fx.pool, &fx.tag, "interpreter").await;
    let (status, _) = visit_invoices(&fx, &bearer(interpreter, "interpreter")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = set_links(&fx, &bearer(interpreter, "interpreter"), invoice, &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Emptying the set leaves the invoice with the order alone.
    let (status, _) = set_links(&fx, &fx.pm, invoice, &[]).await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = visit_invoices(&fx, &fx.pm).await;
    assert_eq!(body["items"][0]["appointment_ids"], json!([]));
}

#[tokio::test]
async fn pipeline_names_the_interpreter_hours_of_each_visit() {
    let Some(fx) = fixture().await else {
        return;
    };
    let visit = seed_order_visit(&fx, day(-1), "09:00", "10:00").await;
    let interpreter = seed_user(&fx.pool, &fx.tag, "interpreter").await;
    sqlx::query(
        "UPDATE appointments SET interpreter_id = $2, interpreter_response = 'accepted', interpreter_needed = true WHERE id = $1",
    )
    .bind(visit)
    .bind(interpreter)
    .execute(&fx.pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO interpreter_reports (appointment_id, interpreter_id, hours, report_text, approval_status)
           VALUES ($1, $2, 2.5, 'Synthetic report', 'pending')"#,
    )
    .bind(visit)
    .bind(interpreter)
    .execute(&fx.pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/orders/{}/pipeline", fx.order_id),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = body["appointments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == json!(visit))
        .unwrap_or_else(|| panic!("visit missing: {body}"));
    assert_eq!(row["report_hours"], json!(2.5));
    assert_eq!(row["report_status"], "pending");
    assert_eq!(row["interpreter_needed"], true);
}

// Grid drafts of a lead's order (owner 2026-11-13): saved while the order has
// no patient, turned into visits by the batch once it has one.

async fn seed_lead_order(fx: &Fixture) -> (Uuid, Uuid) {
    let lead: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, created_by)
           VALUES ('Synthetic', $1, $2, $3) RETURNING id"#,
    )
    .bind(format!("Lead {}", fx.tag))
    .bind(format!("{}@example.com", fx.tag))
    .bind(fx.pm_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    let order: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, source_lead_id, needs_description, created_by)
           VALUES ($1, $2, 'Synthetic lead order', $3) RETURNING id"#,
    )
    .bind(format!("A-LEAD-{}", fx.tag))
    .bind(lead)
    .bind(fx.pm_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    (lead, order)
}

#[tokio::test]
async fn a_lead_order_keeps_a_grid_draft_that_the_batch_turns_into_visits() {
    let Some(fx) = fixture().await else {
        return;
    };
    let (_lead, lead_order) = seed_lead_order(&fx).await;
    let drafts_path = format!("/api/v1/orders/{lead_order}/visit-drafts");
    let mut first = visit(&fx, fx.doctor_a, day(20), "09:00", "10:00");
    first["interpreter_needed"] = json!(true);
    let second = visit(&fx, fx.doctor_b, day(20), "11:00", "11:45");

    // No patient yet: the batch is refused, the draft is saved.
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/orders/{lead_order}/appointments/batch"),
        &fx.pm,
        Some(json!({ "dry_run": true, "items": [first.clone()] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "order_without_patient");
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &drafts_path,
        &fx.pm,
        Some(json!({ "items": [first, second] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(&fx.app, "GET", &drafts_path, &fx.pm, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["time_start"], "09:00");
    assert_eq!(items[0]["interpreter_needed"], true);
    assert_eq!(items[1]["doctor_id"], json!(fx.doctor_b));

    // The busy time of the lead's grid shows the doctors' bookings only.
    seed_foreign_booking(&fx, fx.doctor_a, day(20), "13:00", "14:00").await;
    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!(
            "/api/v1/orders/{lead_order}/appointments/busy?from={}&to={}&doctor_ids={}",
            day(20),
            day(20),
            fx.doctor_a
        ),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["items"][0]["scopes"], json!(["doctor"]));

    // A doctor of another provider is refused; an interpreter may not plan.
    let other_provider = seed_provider(&fx.pool, &format!("{}-p3", fx.tag)).await;
    let mut wrong = visit(&fx, fx.doctor_a, day(21), "09:00", "10:00");
    wrong["provider_id"] = json!(other_provider);
    let (status, _) = json_request(
        &fx.app,
        "POST",
        &drafts_path,
        &fx.pm,
        Some(json!({ "items": [wrong] })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let interpreter = seed_user(&fx.pool, &fx.tag, "interpreter").await;
    let (status, _) = json_request(
        &fx.app,
        "GET",
        &drafts_path,
        &bearer(interpreter, "interpreter"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, body) = json_request(&fx.app, "GET", &drafts_path, &fx.pm, None).await;
    assert_eq!(
        body["items"].as_array().unwrap().len(),
        2,
        "a refused save keeps the draft"
    );

    // The order gets its patient; creating the visits removes the draft.
    sqlx::query("UPDATE orders SET patient_id = $2 WHERE id = $1")
        .bind(lead_order)
        .bind(fx.patient_id)
        .execute(&fx.pool)
        .await
        .unwrap();
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/orders/{lead_order}/appointments/batch"),
        &fx.pm,
        Some(json!({ "items": [visit(&fx, fx.doctor_b, day(20), "11:00", "11:45")] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, body) = json_request(&fx.app, "GET", &drafts_path, &fx.pm, None).await;
    assert_eq!(body["items"], json!([]));
    let saved_audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'save_order_visit_drafts' AND entity_id = $1",
    )
    .bind(lead_order)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    assert_eq!(saved_audit, 1);
}

#[tokio::test]
async fn a_planner_turns_the_ceos_own_draft_booking_into_visits() {
    let Some(fx) = fixture().await else {
        return;
    };
    let ceo = seed_user(&fx.pool, &fx.tag, "ceo").await;
    let ceo_bearer = bearer(ceo, "ceo");
    let drafts_path = format!("/api/v1/orders/{}/visit-drafts", fx.order_id);
    let mut planned = visit(&fx, fx.doctor_a, day(30), "09:00", "10:00");
    planned["interpreter_id"] = json!(ceo);

    // Nobody but the CEO lays the CEO into a draft.
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &drafts_path,
        &fx.pm,
        Some(json!({ "items": [planned.clone()] })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &drafts_path,
        &ceo_bearer,
        Some(json!({ "items": [planned.clone()] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The planner sees who is booked and turns the draft into visits.
    let (status, body) = json_request(&fx.app, "GET", &drafts_path, &fx.pm, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"][0]["interpreter_id"], json!(ceo));
    assert!(
        body["items"][0]["interpreter_name"]
            .as_str()
            .is_some_and(|name| !name.is_empty()),
        "{body}"
    );
    let (status, body) = post_batch(&fx, &fx.pm, false, vec![planned]).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let created = Uuid::parse_str(body["created"][0]["id"].as_str().unwrap()).unwrap();
    let interpreter: Option<Uuid> =
        sqlx::query_scalar("SELECT interpreter_id FROM appointments WHERE id = $1")
            .bind(created)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(interpreter, Some(ceo));

    // The draft is gone with the visits: the planner cannot book the CEO anew.
    let mut again = visit(&fx, fx.doctor_a, day(31), "09:00", "10:00");
    again["interpreter_id"] = json!(ceo);
    let (status, body) = post_batch(&fx, &fx.pm, false, vec![again]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(failure_codes(&body), vec![(0, "invalid".to_string())]);
}

// A paused order (owner 2026-12-08, QA T2-34): no new visits and no new
// planned services until it is resumed; what was planned is still delivered.
#[tokio::test]
async fn a_paused_order_takes_no_new_visits_or_services_but_delivery_stays_open() {
    let Some(fx) = fixture().await else {
        return;
    };
    let status_path = format!("/api/v1/orders/{}/status", fx.order_id);
    let planned: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency, vat_rate, status
           ) VALUES ($1, $2, 'Synthetic planned service', 1, 100, 'EUR', 19, 'planned')
           RETURNING id"#,
    )
    .bind(fx.order_id)
    .bind(fx.patient_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();

    // The pause needs its reason; the reason is kept with the status change.
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &status_path,
        &fx.pm,
        Some(json!({ "status": "paused", "reason": " x " })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "order_pause_reason_length");
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &status_path,
        &fx.pm,
        Some(json!({ "status": "paused", "reason": "  Patient travels later  " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let note: Option<String> = sqlx::query_scalar(
        r#"SELECT context ->> 'note' FROM audit_log
           WHERE action = 'update_order_status' AND entity_type = 'order' AND entity_id = $1
             AND context ->> 'status' = 'paused'"#,
    )
    .bind(fx.order_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    assert_eq!(note.as_deref(), Some("Patient travels later"));
    // The order shows who paused it, when and why (QA T2-33).
    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/orders/{}", fx.order_id),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let latest = &body["lifecycle"]["status_history"][0];
    assert_eq!(latest["status"], "paused", "{body}");
    assert_eq!(latest["from_status"], "active");
    assert_eq!(latest["note"], "Patient travels later");
    assert!(
        latest["changed_by_name"]
            .as_str()
            .is_some_and(|name| name.starts_with("patient_manager ")),
        "{latest}"
    );
    assert!(
        latest["created_at"]
            .as_str()
            .is_some_and(|at| !at.is_empty())
    );

    // No visits from the grid, not even as a dry run, and no single visit.
    let (status, body) = post_batch(
        &fx,
        &fx.pm,
        true,
        vec![visit(&fx, fx.doctor_a, day(40), "09:00", "10:00")],
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "order_paused");
    let (status, body) = json_request(
        &fx.app,
        "POST",
        "/api/v1/appointments",
        &fx.pm,
        Some(json!({
            "patient_id": fx.patient_id,
            "order_id": fx.order_id,
            "provider_id": fx.provider_id,
            "doctor_id": fx.doctor_a,
            "appointment_type": "medical",
            "title": "Visit while paused",
            "date": day(40).to_string(),
            "time_start": "11:00",
            "time_end": "12:00",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "order_paused");
    assert_eq!(order_visit_count(&fx).await, 0);

    // No new planned service either.
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/orders/{}/leistungen", fx.order_id),
        &fx.pm,
        Some(json!({
            "description": "Synthetic transfer",
            "quantity": 1.0,
            "unit_price": 120.0,
            "vat_rate": 19.0,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "order_paused");
    let lines: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM order_leistungen WHERE order_id = $1")
            .bind(fx.order_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(lines, 1);

    // What was planned is still marked delivered.
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!(
            "/api/v1/orders/{}/leistungen/{planned}/deliver",
            fx.order_id
        ),
        &fx.pm,
        Some(json!({ "service_date": day(-1).to_string() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let delivered: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT delivered_at FROM order_leistungen WHERE id = $1")
            .bind(planned)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert!(delivered.is_some());

    // Resumed, the order plans again; resuming needs no reason.
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &status_path,
        &fx.pm,
        Some(json!({ "status": "active" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/orders/{}", fx.order_id),
        &fx.pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let history = &body["lifecycle"]["status_history"];
    assert_eq!(history[0]["status"], "active", "{body}");
    assert_eq!(history[0]["note"], Value::Null);
    assert_eq!(history[1]["status"], "paused");
    let (status, body) = post_batch(
        &fx,
        &fx.pm,
        true,
        vec![visit(&fx, fx.doctor_a, day(40), "09:00", "10:00")],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true);
}

/// «Весь день» on the grid (owner 2026-12-10): an all-day item of the batch
/// follows the rules of `POST /appointments`.
fn all_day_visit(fx: &Fixture, doctor: Uuid, date: NaiveDate, end_date: NaiveDate) -> Value {
    json!({
        "provider_id": fx.provider_id,
        "doctor_id": doctor,
        "title": "Stationärer Aufenthalt",
        "date": date.to_string(),
        "end_date": end_date.to_string(),
        "time_start": null,
        "time_end": null,
        "all_day": true,
    })
}

#[tokio::test]
async fn an_all_day_grid_visit_has_no_times_and_frames_the_patients_other_visits() {
    let Some(fx) = fixture().await else {
        return;
    };
    // With times it is refused with the code of the single create.
    let mut with_times = all_day_visit(&fx, fx.doctor_a, day(30), day(31));
    with_times["time_start"] = json!("09:00");
    with_times["time_end"] = json!("10:00");
    let (status, body) = post_batch(&fx, &fx.pm, false, vec![with_times]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        failure_codes(&body),
        vec![(0, "appointment_all_day_with_times".to_string())]
    );
    // A timed item still needs its times.
    let mut no_times = visit(&fx, fx.doctor_b, day(30), "09:00", "10:00");
    no_times["time_start"] = json!(null);
    no_times["time_end"] = json!(null);
    let (status, body) = post_batch(&fx, &fx.pm, false, vec![no_times]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(failure_codes(&body), vec![(0, "invalid".to_string())]);

    // The stay's doctor is still taken on its days.
    let (status, body) = post_batch(
        &fx,
        &fx.pm,
        true,
        vec![
            all_day_visit(&fx, fx.doctor_a, day(30), day(31)),
            visit(&fx, fx.doctor_a, day(31), "09:00", "10:00"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        failure_codes(&body),
        vec![
            (0, "batch_overlap".to_string()),
            (1, "batch_overlap".to_string())
        ]
    );
    assert_eq!(body["failures"][0]["scopes"], json!(["doctor"]));
    assert_eq!(order_visit_count(&fx).await, 0);

    // The patient's examination with another doctor lies inside the stay.
    let (status, body) = post_batch(
        &fx,
        &fx.pm,
        false,
        vec![
            all_day_visit(&fx, fx.doctor_a, day(30), day(31)),
            visit(&fx, fx.doctor_b, day(31), "09:00", "10:00"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let stay_id: Uuid = body["created"][0]["id"].as_str().unwrap().parse().unwrap();
    let (all_day, time_start, end_date): (bool, Option<chrono::NaiveTime>, Option<NaiveDate>) =
        sqlx::query_as("SELECT all_day, time_start, end_date FROM appointments WHERE id = $1")
            .bind(stay_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert!(all_day);
    assert_eq!(time_start, None);
    assert_eq!(end_date, Some(day(31)));
    let audited: Option<Value> = sqlx::query_scalar(
        "SELECT context FROM audit_log WHERE action = 'create_appointment' AND entity_id = $1",
    )
    .bind(stay_id)
    .fetch_optional(&fx.pool)
    .await
    .unwrap();
    assert_eq!(
        audited.map(|details| details["all_day"].clone()),
        Some(json!(true))
    );

    // A later visit of the patient inside the stay passes the existing-booking check.
    let (status, body) = post_batch(
        &fx,
        &fx.pm,
        true,
        vec![visit(&fx, fx.doctor_b, day(30), "14:00", "15:00")],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true, "{body}");
}

#[tokio::test]
async fn a_lead_order_draft_keeps_an_all_day_line() {
    let Some(fx) = fixture().await else {
        return;
    };
    let (_lead, lead_order) = seed_lead_order(&fx).await;
    let drafts_path = format!("/api/v1/orders/{lead_order}/visit-drafts");
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &drafts_path,
        &fx.pm,
        Some(json!({ "items": [
            all_day_visit(&fx, fx.doctor_a, day(40), day(42)),
            visit(&fx, fx.doctor_b, day(41), "09:00", "10:00"),
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(&fx.app, "GET", &drafts_path, &fx.pm, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"][0]["all_day"], true, "{body}");
    assert_eq!(body["items"][0]["time_start"], json!(null));
    assert_eq!(body["items"][0]["end_date"], day(42).to_string());
    assert_eq!(body["items"][1]["all_day"], false);
    assert_eq!(body["items"][1]["time_start"], "09:00");

    let mut with_times = all_day_visit(&fx, fx.doctor_a, day(40), day(42));
    with_times["time_start"] = json!("09:00");
    with_times["time_end"] = json!("10:00");
    let (status, _) = json_request(
        &fx.app,
        "POST",
        &drafts_path,
        &fx.pm,
        Some(json!({ "items": [with_times] })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}
