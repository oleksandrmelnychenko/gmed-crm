use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

fn auth_header_for(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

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
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let payload = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    (status, payload)
}

async fn seed_user(pool: &PgPool, role: &str, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!("booking-{tag}@example.test"))
    .bind(format!("Booking User {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (
               patient_id, first_name, last_name, birth_date, gender, created_by
           ) VALUES ($1, 'Booking', 'Workflow', '1990-01-01', 'diverse', $2)
           RETURNING id"#,
    )
    .bind(format!("BOOKING-{tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_provider(pool: &PgPool, provider_type: &str, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (
               name, provider_type, address_street, address_city, address_country, phone, email
           ) VALUES ($1, $2, 'Airport Terminal 1', 'München', 'Deutschland', '+49 89 555', $3)
           RETURNING id"#,
    )
    .bind(format!("Booking Partner {tag}"))
    .bind(provider_type)
    .bind(format!("reservation-{tag}@example.test"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_service(
    pool: &PgPool,
    patient_id: Uuid,
    concierge_id: Uuid,
    created_by: Uuid,
    tag: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO concierge_services (
               patient_id, assigned_concierge_id, service_kind, title, status, created_by
           ) VALUES ($1, $2, 'transfer', $3, 'planned', $4)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(concierge_id)
    .bind(format!("Airport pickup {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_general_task(
    pool: &PgPool,
    patient_id: Uuid,
    assigned_to: Uuid,
    assigned_by: Uuid,
    tag: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO tasks (
               title, assigned_to, assigned_by, patient_id, task_scope,
               task_kind, status, service_status, currency
           ) VALUES ($1, $2, $3, $4, 'general', 'task', 'open', 'planned', 'EUR')
           RETURNING id"#,
    )
    .bind(format!("Airport transfer task {tag}"))
    .bind(assigned_to)
    .bind(assigned_by)
    .bind(patient_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn booking_body(request_id: Uuid, provider_id: Uuid, booking_state: &str) -> Value {
    json!({
        "request_id": request_id,
        "provider_id": provider_id,
        "booking_state": booking_state,
        "channel": "phone",
        "contact_person": "Anna Dispatch",
        "vendor_contact": "+49 89 555",
        "booking_reference": if booking_state == "confirmed" { Some("CAR-2026-0819") } else { None },
        "starts_at": "2026-08-21T10:00:00Z",
        "ends_at": "2026-08-21T11:00:00Z",
        "service_address": "Terminal 1, Munich Airport",
        "note": "Meet at arrivals"
    })
}

#[tokio::test]
async fn general_task_booking_is_task_native_and_manager_accessible() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let assignee_id = seed_user(&ctx.pool, "concierge", &format!("task-owner-{tag}")).await;
    let other_id = seed_user(&ctx.pool, "concierge", &format!("task-other-{tag}")).await;
    let manager_id = seed_user(&ctx.pool, "patient_manager", &format!("task-manager-{tag}")).await;
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id, &format!("task-{tag}")).await;
    // The pool rule: a patient manager reaches the task's sub-routes through the patient assignment.
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(manager_id)
    .bind(ctx.admin_id)
    .execute(&ctx.pool)
    .await
    .expect("assign manager");
    let provider_id = seed_provider(&ctx.pool, "non_medical", &format!("task-{tag}")).await;
    let task_id = seed_general_task(&ctx.pool, patient_id, assignee_id, ctx.admin_id, &tag).await;
    let path = format!("/api/v1/tasks/{task_id}/book-provider");
    let request_id = Uuid::new_v4();

    let (status, requested) = json_request(
        &ctx.app,
        "POST",
        &path,
        &auth_header_for(assignee_id, "concierge"),
        Some(booking_body(request_id, provider_id, "requested")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{requested}");
    assert_eq!(requested["task"]["id"], task_id.to_string());
    assert_eq!(requested["task"]["service_status"], "booked");
    assert_eq!(requested["task"]["provider_id"], provider_id.to_string());

    let interaction_id = requested["interaction_id"].clone();
    let (status, replayed) = json_request(
        &ctx.app,
        "POST",
        &path,
        &auth_header_for(assignee_id, "concierge"),
        Some(booking_body(request_id, provider_id, "requested")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{replayed}");
    assert_eq!(replayed["interaction_id"], interaction_id);

    let (status, confirmed) = json_request(
        &ctx.app,
        "POST",
        &path,
        &auth_header_for(manager_id, "patient_manager"),
        Some(booking_body(Uuid::new_v4(), provider_id, "confirmed")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{confirmed}");
    assert_eq!(confirmed["task"]["service_status"], "confirmed");

    let (status, forbidden) = json_request(
        &ctx.app,
        "POST",
        &path,
        &auth_header_for(other_id, "concierge"),
        Some(booking_body(Uuid::new_v4(), provider_id, "confirmed")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");

    // The CEO assistant reads services but never books them.
    let assistant_id =
        seed_user(&ctx.pool, "ceo_assistant", &format!("task-assistant-{tag}")).await;
    let (status, assistant_forbidden) = json_request(
        &ctx.app,
        "POST",
        &path,
        &auth_header_for(assistant_id, "ceo_assistant"),
        Some(booking_body(Uuid::new_v4(), provider_id, "confirmed")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{assistant_forbidden}");

    // Booking started the open task once, with a history entry.
    let (task_status, starts): (String, i64) = sqlx::query_as(
        r#"SELECT task.status,
                  (SELECT count(*) FROM concierge_operational_task_events event
                   WHERE event.task_id = task.id
                     AND event.event_type = 'status_changed'
                     AND event.payload ->> 'reason' = 'provider_booked')
           FROM tasks task WHERE task.id = $1"#,
    )
    .bind(task_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(task_status, "in_progress");
    assert_eq!(starts, 1);

    let persisted: (String, String, Option<Uuid>, i64) = sqlx::query_as(
        r#"SELECT task_scope, service_status, concierge_service_id,
                  (SELECT count(*) FROM concierge_service_partner_interactions interaction
                   WHERE interaction.task_id = task.id
                     AND interaction.concierge_service_id IS NULL)
           FROM tasks task WHERE task.id = $1"#,
    )
    .bind(task_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(persisted.0, "general");
    assert_eq!(persisted.1, "confirmed");
    assert_eq!(persisted.2, None);
    assert_eq!(persisted.3, 2);

    let inactive_provider_id =
        seed_provider(&ctx.pool, "non_medical", &format!("inactive-{tag}")).await;
    sqlx::query("UPDATE providers SET is_active = false WHERE id = $1")
        .bind(inactive_provider_id)
        .execute(&ctx.pool)
        .await
        .unwrap();
    let inactive_task_id = seed_general_task(
        &ctx.pool,
        patient_id,
        assignee_id,
        ctx.admin_id,
        &format!("inactive-{tag}"),
    )
    .await;
    let (status, inactive) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/tasks/{inactive_task_id}/book-provider"),
        &auth_header_for(assignee_id, "concierge"),
        Some(booking_body(
            Uuid::new_v4(),
            inactive_provider_id,
            "requested",
        )),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{inactive}");
}

/// QA C2-15: the CEO booked a transfer that had no concierge, and the new task
/// went to the CEO. It goes to the patient's coordinating concierge; the CEO
/// stays its author.
#[tokio::test]
async fn a_service_without_concierge_gets_the_patients_concierge_as_executor() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let ceo_id = seed_user(&ctx.pool, "ceo", &format!("queue-ceo-{tag}")).await;
    let concierge_id = seed_user(&ctx.pool, "concierge", &format!("queue-concierge-{tag}")).await;
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id, &format!("queue-{tag}")).await;
    let provider_id = seed_provider(&ctx.pool, "non_medical", &format!("queue-{tag}")).await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(concierge_id)
    .bind(ctx.admin_id)
    .execute(&ctx.pool)
    .await
    .unwrap();
    let service_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO concierge_services (
               patient_id, service_kind, title, status, created_by
           ) VALUES ($1, 'transfer', $2, 'planned', $3)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(format!("Flughafentransfer {tag}"))
    .bind(ceo_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    let (status, booked) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/book-provider"),
        &auth_header_for(ceo_id, "ceo"),
        Some(booking_body(Uuid::new_v4(), provider_id, "confirmed")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{booked}");
    let (task_id, assigned_to, assigned_by): (Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT id, assigned_to, assigned_by FROM tasks WHERE id = concierge_service_canonical_task_id($1)",
    )
    .bind(service_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(
        assigned_to, concierge_id,
        "the patient's concierge works it"
    );
    assert_eq!(assigned_by, ceo_id, "the booking CEO stays the author");

    // QA C3-07: the service takes its task's concierge, so the task detail
    // names the service and offers its booking ("Подтвердить бронь").
    let service_concierge: Option<Uuid> =
        sqlx::query_scalar("SELECT assigned_concierge_id FROM concierge_services WHERE id = $1")
            .bind(service_id)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(service_concierge, Some(concierge_id));
    let (status, detail) = json_request(
        &ctx.app,
        "GET",
        &format!("/api/v1/concierge-operational-items/{task_id}"),
        &auth_header_for(ceo_id, "ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(
        detail["item"]["concierge_service_id"],
        service_id.to_string()
    );
}

#[tokio::test]
async fn assigned_concierge_books_non_medical_partner_with_retry_safe_history() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&ctx.pool, "concierge", &format!("owner-{tag}")).await;
    let other_id = seed_user(&ctx.pool, "concierge", &format!("other-{tag}")).await;
    let manager_id = seed_user(&ctx.pool, "patient_manager", &format!("manager-{tag}")).await;
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id, &tag).await;
    let provider_id = seed_provider(&ctx.pool, "non_medical", &tag).await;
    let service_id = seed_service(&ctx.pool, patient_id, concierge_id, ctx.admin_id, &tag).await;
    let path = format!("/api/v1/concierge-services/{service_id}/book-provider");
    let bearer = auth_header_for(concierge_id, "concierge");
    let request_id = Uuid::new_v4();
    let requested_body = booking_body(request_id, provider_id, "requested");

    let (status, requested) = json_request(
        &ctx.app,
        "POST",
        &path,
        &bearer,
        Some(requested_body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{requested}");
    assert_eq!(requested["service"]["status"], "booked");
    assert_eq!(requested["service"]["provider_id"], provider_id.to_string());
    assert_eq!(
        requested["service"]["service_address"],
        "Terminal 1, Munich Airport"
    );
    let first_interaction = requested["interaction_id"].clone();

    let (status, retry) =
        json_request(&ctx.app, "POST", &path, &bearer, Some(requested_body)).await;
    assert_eq!(status, StatusCode::OK, "{retry}");
    assert_eq!(retry["interaction_id"], first_interaction);

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM concierge_service_partner_interactions WHERE concierge_service_id = $1",
    )
    .bind(service_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(count, 1);

    let (status, duplicate_operation) = json_request(
        &ctx.app,
        "POST",
        &path,
        &bearer,
        Some(booking_body(Uuid::new_v4(), provider_id, "requested")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{duplicate_operation}");

    let (status, forbidden) = json_request(
        &ctx.app,
        "POST",
        &path,
        &auth_header_for(other_id, "concierge"),
        Some(booking_body(Uuid::new_v4(), provider_id, "confirmed")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");

    let (status, manager_forbidden) = json_request(
        &ctx.app,
        "POST",
        &path,
        &auth_header_for(manager_id, "patient_manager"),
        Some(booking_body(Uuid::new_v4(), provider_id, "confirmed")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{manager_forbidden}");

    let (status, generic_manager_forbidden) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/partner-interactions"),
        &auth_header_for(manager_id, "patient_manager"),
        Some(json!({
            "channel": "phone",
            "direction": "outbound",
            "outcome": "booking_confirmed",
            "contact_person": "Bypass attempt"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{generic_manager_forbidden}");

    let (status, generic_bypass) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/update"),
        &bearer,
        Some(json!({ "status": "confirmed" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{generic_bypass}");

    let (status, confirmed) = json_request(
        &ctx.app,
        "POST",
        &path,
        &bearer,
        Some(booking_body(Uuid::new_v4(), provider_id, "confirmed")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{confirmed}");
    assert_eq!(confirmed["service"]["status"], "confirmed");
    assert_eq!(confirmed["service"]["booking_reference"], "CAR-2026-0819");

    let outcomes: Vec<String> = sqlx::query_scalar(
        r#"SELECT outcome
           FROM concierge_service_partner_interactions
           WHERE concierge_service_id = $1
           ORDER BY occurred_at, created_at"#,
    )
    .bind(service_id)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(outcomes, vec!["booking_requested", "booking_confirmed"]);

    let cancelled_service_id = seed_service(
        &ctx.pool,
        patient_id,
        concierge_id,
        ctx.admin_id,
        "cancelled",
    )
    .await;
    sqlx::query("UPDATE concierge_services SET status = 'cancelled' WHERE id = $1")
        .bind(cancelled_service_id)
        .execute(&ctx.pool)
        .await
        .unwrap();
    let (status, cancelled_bypass) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/concierge-services/{cancelled_service_id}/partner-interactions"),
        &bearer,
        Some(json!({
            "channel": "phone",
            "direction": "outbound",
            "outcome": "booking_confirmed",
            "contact_person": "Late confirmation"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{cancelled_bypass}");
    let cancelled_state: (String, i64) = sqlx::query_as(
        r#"SELECT cs.status,
                  (SELECT count(*) FROM concierge_service_partner_interactions pi
                   WHERE pi.concierge_service_id = cs.id)
           FROM concierge_services cs
           WHERE cs.id = $1"#,
    )
    .bind(cancelled_service_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(cancelled_state, ("cancelled".to_string(), 0));
}

#[tokio::test]
async fn concierge_booking_rejects_medical_provider_and_unknown_clinical_payload() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&ctx.pool, "concierge", &format!("privacy-{tag}")).await;
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id, &format!("privacy-{tag}")).await;
    let medical_provider_id = seed_provider(&ctx.pool, "medical", &format!("medical-{tag}")).await;
    let service_id = seed_service(&ctx.pool, patient_id, concierge_id, ctx.admin_id, &tag).await;
    let path = format!("/api/v1/concierge-services/{service_id}/book-provider");
    let bearer = auth_header_for(concierge_id, "concierge");

    let (status, medical) = json_request(
        &ctx.app,
        "POST",
        &path,
        &bearer,
        Some(booking_body(
            Uuid::new_v4(),
            medical_provider_id,
            "requested",
        )),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{medical}");

    let mut clinical_payload = booking_body(Uuid::new_v4(), medical_provider_id, "requested");
    clinical_payload["diagnosis"] = json!("must never be accepted here");
    let (status, unknown) =
        json_request(&ctx.app, "POST", &path, &bearer, Some(clinical_payload)).await;
    assert!(
        matches!(
            status,
            StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY
        ),
        "{unknown}"
    );
}

/// QA T7-15: without a typed place the booking takes the partner's postal
/// address, postal code included.
#[tokio::test]
async fn booking_without_a_place_takes_the_partner_address_with_postal_code() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let ceo_id = seed_user(&ctx.pool, "ceo", &format!("zip-ceo-{tag}")).await;
    let concierge_id = seed_user(&ctx.pool, "concierge", &format!("zip-concierge-{tag}")).await;
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id, &format!("zip-{tag}")).await;
    let provider_id = seed_provider(&ctx.pool, "non_medical", &format!("zip-{tag}")).await;
    sqlx::query("UPDATE providers SET address_zip = '85356' WHERE id = $1")
        .bind(provider_id)
        .execute(&ctx.pool)
        .await
        .unwrap();
    let service_id = seed_service(&ctx.pool, patient_id, concierge_id, ctx.admin_id, &tag).await;

    let mut body = booking_body(Uuid::new_v4(), provider_id, "requested");
    body["service_address"] = Value::Null;
    let (status, booked) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/book-provider"),
        &auth_header_for(ceo_id, "ceo"),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{booked}");
    assert_eq!(
        booked["service"]["service_address"],
        "Airport Terminal 1, 85356 München, Deutschland"
    );
}
