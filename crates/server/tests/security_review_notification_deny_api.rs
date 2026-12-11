//! Security review 2026-12-11 (F-035, F-067, F-089, F-118): a staff notice
//! that names a patient is neither written for a recipient whose explicit
//! rules deny that patient (or the document), nor shown to a reader whose
//! deny came after it was written. Synthetic data only.

use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

fn bearer(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

async fn call(
    app: &axum::Router,
    method: &str,
    path: &str,
    auth: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", auth)
        .header("Content-Type", "application/json")
        .body(match body {
            Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
            None => Body::empty(),
        })
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn multipart_upload(
    app: &axum::Router,
    path: &str,
    auth: &str,
    text_fields: &[(&str, &str)],
    file_name: &str,
    file_bytes: &[u8],
) -> (StatusCode, Value) {
    let boundary = format!("----gmed-boundary-{}", Uuid::new_v4().simple());
    let mut body = Vec::new();
    for (name, value) in text_fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: application/pdf\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header("Authorization", auth)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn tag() -> String {
    Uuid::new_v4().simple().to_string()[..10].to_string()
}

async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!(
        "notice-deny-{tag}-{}@example.test",
        Uuid::new_v4().simple()
    ))
    .bind(format!("Notice {role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, admin: Uuid, tag: &str, suffix: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, 'Notice', $2, '1990-01-01', 'diverse', $3)
           RETURNING id"#,
    )
    .bind(format!("ND-{tag}-{suffix}"))
    .bind(format!("Lastname{suffix}{tag}"))
    .bind(admin)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn assign(pool: &PgPool, patient: Uuid, user: Uuid, admin: Uuid) {
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient)
    .bind(user)
    .bind(admin)
    .execute(pool)
    .await
    .unwrap();
}

async fn deny(pool: &PgPool, user: Uuid, role: &str, resource_type: &str, id: Uuid, admin: Uuid) {
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
               user_id, granted_for_role, resource_type, scope_type,
               resource_id, capability, effect, granted_by
           ) VALUES ($1, $2, $3, 'record', $4, 'view', 'deny', $5)"#,
    )
    .bind(user)
    .bind(role)
    .bind(resource_type)
    .bind(id)
    .bind(admin)
    .execute(pool)
    .await
    .unwrap();
}

async fn notices(pool: &PgPool, user: Uuid, kind: &str, entity_id: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM user_notifications WHERE user_id = $1 AND kind = $2 AND entity_id = $3",
    )
    .bind(user)
    .bind(kind)
    .bind(entity_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// F-035: a due appointment reminder is not delivered to a recipient whose
/// explicit rules deny the visit's patient.
#[tokio::test]
async fn appointment_reminder_is_held_back_from_a_denied_recipient() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (pool, admin) = (ctx.pool.clone(), ctx.admin_id);
    let tag = tag();
    let allowed = seed_user(&pool, &tag, "patient_manager").await;
    let denied = seed_user(&pool, &tag, "patient_manager").await;
    let patient = seed_patient(&pool, admin, &tag, "R").await;
    assign(&pool, patient, allowed, admin).await;
    assign(&pool, patient, denied, admin).await;
    deny(&pool, denied, "patient_manager", "patient", patient, admin).await;
    let appointment: Uuid = sqlx::query_scalar(
        r#"INSERT INTO appointments (
               patient_id, appointment_type, title, date, time_start, time_end, status, created_by
           ) VALUES ($1, 'internal', 'Notice visit', CURRENT_DATE + 3, '10:00', '11:00', 'planned', $2)
           RETURNING id"#,
    )
    .bind(patient)
    .bind(admin)
    .fetch_one(&pool)
    .await
    .unwrap();
    for user in [allowed, denied] {
        sqlx::query(
            r#"INSERT INTO reminders (appointment_id, user_id, remind_at, title)
               VALUES ($1, $2, now() - interval '5 minutes', 'Notice reminder')"#,
        )
        .bind(appointment)
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    }

    gmed_server::routes::appointments::run_appointment_reminder_delivery_once(&ctx.state).await;

    assert_eq!(
        notices(&pool, allowed, "appointment_reminder", appointment).await,
        1
    );
    assert_eq!(
        notices(&pool, denied, "appointment_reminder", appointment).await,
        0
    );
}

/// F-067: the validity notice skips a manager denied the patient or the
/// document; when every assigned manager is denied, the next tier is told.
#[tokio::test]
async fn document_validity_notice_skips_denied_managers() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (pool, admin) = (ctx.pool.clone(), ctx.admin_id);
    let tag = tag();
    let allowed = seed_user(&pool, &tag, "patient_manager").await;
    let patient_denied = seed_user(&pool, &tag, "patient_manager").await;
    let document_denied = seed_user(&pool, &tag, "patient_manager").await;
    let shared = seed_patient(&pool, admin, &tag, "V").await;
    let lonely = seed_patient(&pool, admin, &tag, "W").await;
    for user in [allowed, patient_denied, document_denied] {
        assign(&pool, shared, user, admin).await;
    }
    assign(&pool, lonely, patient_denied, admin).await;
    let today = gmed_server::app_time::today();
    let mut documents = Vec::new();
    for patient in [shared, lonely] {
        let id = Uuid::new_v4();
        sqlx::query(
            r#"INSERT INTO documents (
                   id, patient_id, auto_name, original_filename, art, category, status,
                   visibility, is_medical, mime_type, file_size, version_root_document_id,
                   version_number, uploaded_by
               ) VALUES ($1, $2, 'Reisepass', 'scan.pdf', 'passport', 'identity', 'active',
                         'internal', false, 'application/pdf', 1234, $1, 1, $3)"#,
        )
        .bind(id)
        .bind(patient)
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE documents SET valid_until = $2 WHERE id = $1")
            .bind(id)
            .bind(today - chrono::Duration::days(1))
            .execute(&pool)
            .await
            .unwrap();
        documents.push(id);
    }
    let (shared_doc, lonely_doc) = (documents[0], documents[1]);
    deny(
        &pool,
        patient_denied,
        "patient_manager",
        "patient",
        shared,
        admin,
    )
    .await;
    deny(
        &pool,
        patient_denied,
        "patient_manager",
        "patient",
        lonely,
        admin,
    )
    .await;
    deny(
        &pool,
        document_denied,
        "patient_manager",
        "document",
        shared_doc,
        admin,
    )
    .await;

    gmed_server::services::document_validity::run_on(&ctx.state, today)
        .await
        .unwrap();

    let kind = "document_validity";
    assert_eq!(notices(&pool, allowed, kind, shared_doc).await, 1);
    assert_eq!(notices(&pool, patient_denied, kind, shared_doc).await, 0);
    assert_eq!(notices(&pool, document_denied, kind, shared_doc).await, 0);
    // The only assigned manager is denied: every other manager hears instead.
    assert_eq!(notices(&pool, patient_denied, kind, lonely_doc).await, 0);
    assert_eq!(notices(&pool, allowed, kind, lonely_doc).await, 1);
    let recipients: Vec<Uuid> = sqlx::query_scalar(
        "SELECT unnest(recipients) FROM document_validity_notices WHERE document_id = $1",
    )
    .bind(shared_doc)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(recipients, vec![allowed]);
}

/// F-089: the medication review notice skips a manager denied the patient
/// and falls back to the CEO when no assigned manager is left.
#[tokio::test]
async fn medication_expiry_notice_skips_a_denied_manager() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin) = (ctx.app.clone(), ctx.pool.clone(), ctx.admin_id);
    let tag = tag();
    let allowed = seed_user(&pool, &tag, "patient_manager").await;
    let denied = seed_user(&pool, &tag, "patient_manager").await;
    let shared = seed_patient(&pool, admin, &tag, "M").await;
    let lonely = seed_patient(&pool, admin, &tag, "N").await;
    assign(&pool, shared, allowed, admin).await;
    assign(&pool, shared, denied, admin).await;
    assign(&pool, lonely, denied, admin).await;
    deny(&pool, denied, "patient_manager", "patient", shared, admin).await;
    deny(&pool, denied, "patient_manager", "patient", lonely, admin).await;
    let expired_on = (gmed_server::app_time::today() - chrono::Duration::days(2)).to_string();
    let ceo = bearer(admin, "ceo");
    for patient in [shared, lonely] {
        let (status, body) = call(
            &app,
            "POST",
            &format!("/api/v1/patients/{patient}/medications"),
            &ceo,
            Some(json!({
                "items": [{
                    "handelsname": "Testamin",
                    "wirkstoff": "Testamin",
                    "category": "dauer",
                    "status": "aktiv",
                    "einnahme_bis": expired_on,
                }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    gmed_server::routes::cases::run_medication_expiry_scheduler_once(&ctx.state)
        .await
        .unwrap();

    let kind = "medication_expiry_confirmation";
    assert_eq!(notices(&pool, allowed, kind, shared).await, 1);
    assert_eq!(notices(&pool, denied, kind, shared).await, 0);
    assert_eq!(notices(&pool, denied, kind, lonely).await, 0);
    let fallback: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM user_notifications n
           JOIN users u ON u.id = n.user_id
           WHERE n.kind = $1 AND n.entity_id = $2 AND u.role IN ('ceo', 'ceo_assistant')"#,
    )
    .bind(kind)
    .bind(lonely)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fallback, 1);
}

/// F-118: a portal identity upload is not announced (with the patient's
/// name and the document) to a manager denied the patient.
#[tokio::test]
async fn portal_identity_upload_notice_skips_a_denied_manager() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin) = (ctx.app.clone(), ctx.pool.clone(), ctx.admin_id);
    let tag = tag();
    let allowed = seed_user(&pool, &tag, "patient_manager").await;
    let denied = seed_user(&pool, &tag, "patient_manager").await;
    let login = seed_user(&pool, &tag, "patient").await;
    let patient = seed_patient(&pool, admin, &tag, "U").await;
    for user in [login, allowed, denied] {
        assign(&pool, patient, user, admin).await;
    }
    deny(&pool, denied, "patient_manager", "patient", patient, admin).await;

    let (status, body) = multipart_upload(
        &app,
        "/api/v1/me/documents/upload",
        &bearer(login, "patient"),
        &[
            ("upload_kind", "identity_document"),
            ("auto_name", "Reisepass"),
        ],
        "reisepass.pdf",
        b"%PDF-notice-deny%",
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let document = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    assert_eq!(notices(&pool, allowed, "patient_upload", document).await, 1);
    assert_eq!(notices(&pool, denied, "patient_upload", document).await, 0);
}

/// Re-read: a notice written before the deny disappears from the reader's
/// list and unread count and can no longer be marked read.
#[tokio::test]
async fn notification_list_hides_a_patient_denied_after_delivery() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin) = (ctx.app.clone(), ctx.pool.clone(), ctx.admin_id);
    let tag = tag();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let kept_patient = seed_patient(&pool, admin, &tag, "K").await;
    let denied_patient = seed_patient(&pool, admin, &tag, "D").await;
    assign(&pool, kept_patient, manager, admin).await;
    assign(&pool, denied_patient, manager, admin).await;
    let mut ids = Vec::new();
    for patient in [kept_patient, denied_patient] {
        let id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
               VALUES ($1, 'medication_expiry_confirmation', 'Medication review', 'Synthetic', 'patient', $2)
               RETURNING id"#,
        )
        .bind(manager)
        .bind(patient)
        .fetch_one(&pool)
        .await
        .unwrap();
        ids.push(id);
    }
    let (kept, hidden) = (ids[0], ids[1]);
    let auth = bearer(manager, "patient_manager");

    let listed = |body: &Value| -> Vec<String> {
        body.as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["id"].as_str().map(str::to_string))
            .collect()
    };
    let (status, body) = call(&app, "GET", "/api/v1/notifications", &auth, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(listed(&body).contains(&hidden.to_string()));
    let (_, count) = call(
        &app,
        "GET",
        "/api/v1/notifications/unread-count",
        &auth,
        None,
    )
    .await;
    assert_eq!(count["count"], 2);

    deny(
        &pool,
        manager,
        "patient_manager",
        "patient",
        denied_patient,
        admin,
    )
    .await;

    let (status, body) = call(&app, "GET", "/api/v1/notifications", &auth, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ids = listed(&body);
    assert!(ids.contains(&kept.to_string()), "{body}");
    assert!(!ids.contains(&hidden.to_string()), "{body}");
    let (_, count) = call(
        &app,
        "GET",
        "/api/v1/notifications/unread-count",
        &auth,
        None,
    )
    .await;
    assert_eq!(count["count"], 1);
    let (status, _) = call(
        &app,
        "POST",
        &format!("/api/v1/notifications/{hidden}/read"),
        &auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, "POST", "/api/v1/notifications/read-all", &auth, None).await;
    assert_eq!(status, StatusCode::OK);
    let still_unread: bool =
        sqlx::query_scalar("SELECT NOT is_read FROM user_notifications WHERE id = $1")
            .bind(hidden)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(still_unread);

    // The CEO keeps every notice: no rules apply to it.
    let ceo_notice: Uuid = sqlx::query_scalar(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
           VALUES ($1, 'medication_expiry_confirmation', 'Medication review', 'Synthetic', 'patient', $2)
           RETURNING id"#,
    )
    .bind(admin)
    .bind(denied_patient)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, _) = call(
        &app,
        "POST",
        &format!("/api/v1/notifications/{ceo_notice}/read"),
        &bearer(admin, "ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}
