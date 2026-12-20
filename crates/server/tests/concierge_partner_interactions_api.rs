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
    .bind(format!("{tag}@example.test"))
    .bind(format!("Partner User {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (
               patient_id, first_name, last_name, birth_date, gender, created_by
           ) VALUES ($1, 'Partner', 'Workflow', '1990-01-01', 'diverse', $2)
           RETURNING id"#,
    )
    .bind(format!("PARTNER-{tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_provider(pool: &PgPool, provider_type: &str, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (
               name, provider_type, address_street, address_city, address_country, phone, email
           ) VALUES ($1, $2, 'Testweg 8', 'München', 'Deutschland', '+49 89 123', $3)
           RETURNING id"#,
    )
    .bind(format!("Partner {tag}"))
    .bind(provider_type)
    .bind(format!("booking-{tag}@example.test"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_concierge_service(
    pool: &PgPool,
    patient_id: Uuid,
    provider_id: Uuid,
    concierge_id: Uuid,
    created_by: Uuid,
    title: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO concierge_services (
               patient_id, provider_id, assigned_concierge_id, service_kind, title, created_by
           ) VALUES ($1, $2, $3, 'other', $4, $5)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(concierge_id)
    .bind(title)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_general_partner_task(
    pool: &PgPool,
    patient_id: Uuid,
    provider_id: Uuid,
    assigned_to: Uuid,
    assigned_by: Uuid,
    tag: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO tasks (
               title, assigned_to, assigned_by, patient_id, provider_id,
               task_scope, task_kind, status, currency
           ) VALUES ($1, $2, $3, $4, $5, 'general', 'task', 'open', 'EUR')
           RETURNING id"#,
    )
    .bind(format!("Partner coordination {tag}"))
    .bind(assigned_to)
    .bind(assigned_by)
    .bind(patient_id)
    .bind(provider_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn general_task_owns_partner_history_and_applied_quote() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let assignee_id = seed_user(&ctx.pool, "concierge", &format!("task-owner-{tag}")).await;
    let other_id = seed_user(&ctx.pool, "concierge", &format!("task-other-{tag}")).await;
    let manager_id = seed_user(&ctx.pool, "patient_manager", &format!("task-manager-{tag}")).await;
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id, &format!("task-{tag}")).await;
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
    let task_id = seed_general_partner_task(
        &ctx.pool,
        patient_id,
        provider_id,
        assignee_id,
        ctx.admin_id,
        &tag,
    )
    .await;
    let path = format!("/api/v1/tasks/{task_id}/partner-interactions");

    let (status, interaction) = json_request(
        &ctx.app,
        "POST",
        &path,
        &auth_header_for(assignee_id, "concierge"),
        Some(json!({
            "request_id": Uuid::new_v4(),
            "channel": "email",
            "direction": "inbound",
            "outcome": "quote_received",
            "quoted_cost": 125.40,
            "quoted_currency": "eur"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{interaction}");
    assert_eq!(interaction["task_id"], task_id.to_string());
    assert!(interaction["concierge_service_id"].is_null());
    let interaction_id = Uuid::parse_str(
        interaction["id"]
            .as_str()
            .expect("task partner interaction id"),
    )
    .unwrap();

    let apply_path = format!(
        "/api/v1/tasks/{task_id}/partner-interactions/{interaction_id}/apply-cost-estimate"
    );
    let (status, applied) = json_request(
        &ctx.app,
        "POST",
        &apply_path,
        &auth_header_for(manager_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{applied}");
    assert_eq!(applied["cost_estimate"], "125.40");
    assert_eq!(applied["currency"], "EUR");

    let (status, history) = json_request(
        &ctx.app,
        "GET",
        &path,
        &auth_header_for(manager_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{history}");
    assert_eq!(history.as_array().map(Vec::len), Some(1));
    assert_eq!(history[0]["task_id"], task_id.to_string());
    assert!(history[0]["applied_as_cost_estimate_at"].is_string());

    let (status, forbidden) = json_request(
        &ctx.app,
        "GET",
        &path,
        &auth_header_for(other_id, "concierge"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");

    let row: (rust_decimal::Decimal, Option<Uuid>, Uuid, Option<Uuid>) = sqlx::query_as(
        r#"SELECT task.cost_estimate, task.concierge_service_id,
                  decision.task_id, decision.concierge_service_id
           FROM tasks task
           JOIN concierge_service_cost_estimate_decisions decision
             ON decision.task_id = task.id
           WHERE task.id = $1"#,
    )
    .bind(task_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(row.0.to_string(), "125.40");
    assert_eq!(row.1, None);
    assert_eq!(row.2, task_id);
    assert_eq!(row.3, None);
}

#[tokio::test]
async fn assigned_concierge_records_non_medical_partner_booking_history() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&ctx.pool, "concierge", &format!("owner-{tag}")).await;
    let other_id = seed_user(&ctx.pool, "concierge", &format!("other-{tag}")).await;
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id, &tag).await;
    let provider_id = seed_provider(&ctx.pool, "non_medical", &tag).await;
    let service_id = seed_concierge_service(
        &ctx.pool,
        patient_id,
        provider_id,
        concierge_id,
        ctx.admin_id,
        "Restaurant reservation",
    )
    .await;
    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let other_bearer = auth_header_for(other_id, "concierge");
    let path = format!("/api/v1/concierge-services/{service_id}/partner-interactions");
    let first_request_id = Uuid::new_v4();

    let (status, first) = json_request(
        &ctx.app,
        "POST",
        &path,
        &concierge_bearer,
        Some(json!({
            "request_id": first_request_id,
            "channel": "phone",
            "direction": "outbound",
            "outcome": "quote_received",
            "contact_person": "Anna Booking",
            "note": "Table and transfer option held until 18:00",
            "quoted_cost": 85.5,
            "quoted_currency": "eur"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["provider_id"], provider_id.to_string());
    assert_eq!(first["outcome"], "quote_received");
    assert_eq!(first["quoted_cost"], "85.50");
    assert_eq!(first["quoted_currency"], "EUR");
    assert_eq!(first["recorded_by"], concierge_id.to_string());

    let (status, replayed) = json_request(
        &ctx.app,
        "POST",
        &path,
        &concierge_bearer,
        Some(json!({
            "request_id": first_request_id,
            "channel": "phone",
            "direction": "outbound",
            "outcome": "quote_received",
            "contact_person": "Anna Booking",
            "note": "Table and transfer option held until 18:00",
            "quoted_cost": 85.5,
            "quoted_currency": "eur"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{replayed}");
    assert_eq!(replayed["id"], first["id"]);

    let first_id = Uuid::parse_str(first["id"].as_str().expect("interaction id")).unwrap();
    let apply_path = format!(
        "/api/v1/concierge-services/{service_id}/partner-interactions/{first_id}/apply-cost-estimate"
    );
    let (status, applied) =
        json_request(&ctx.app, "POST", &apply_path, &concierge_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{applied}");
    assert_eq!(applied["interaction_id"], first_id.to_string());
    assert_eq!(applied["cost_estimate"], "85.50");
    assert_eq!(applied["currency"], "EUR");
    assert_eq!(applied["applied_by"], concierge_id.to_string());

    let cost_estimate: rust_decimal::Decimal =
        sqlx::query_scalar("SELECT cost_estimate FROM concierge_services WHERE id = $1")
            .bind(service_id)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(cost_estimate.to_string(), "85.50");

    let (status, duplicate) =
        json_request(&ctx.app, "POST", &apply_path, &concierge_bearer, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{duplicate}");

    let (status, forbidden_apply) =
        json_request(&ctx.app, "POST", &apply_path, &other_bearer, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden_apply}");

    let (status, second) = json_request(
        &ctx.app,
        "POST",
        &path,
        &concierge_bearer,
        Some(json!({
            "channel": "email",
            "direction": "inbound",
            "outcome": "reached",
            "contact_person": "Anna Booking"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");

    let (status, history) = json_request(&ctx.app, "GET", &path, &concierge_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{history}");
    let rows = history.as_array().expect("interaction history");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["outcome"], "quote_received");
    assert_eq!(rows[0]["applied_by"], concierge_id.to_string());
    assert!(rows[0]["applied_as_cost_estimate_at"].is_string());
    assert_eq!(rows[1]["outcome"], "reached");

    let (status, forbidden) = json_request(&ctx.app, "GET", &path, &other_bearer, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM concierge_service_partner_interactions WHERE concierge_service_id = $1",
    )
    .bind(service_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(count, 2);
}

#[tokio::test]
async fn concierge_keeps_vendor_details_of_services_without_a_provider() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&ctx.pool, "concierge", &format!("vendor-{tag}")).await;
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id, &format!("vendor-{tag}")).await;
    let medical_provider_id = seed_provider(&ctx.pool, "medical", &format!("clinic-{tag}")).await;
    let direct_service_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO concierge_services (
               patient_id, assigned_concierge_id, service_kind, title, vendor_name,
               vendor_contact, booking_reference, service_notes, created_by
           ) VALUES ($1, $2, 'other', 'Restaurant dinner', 'Synthetic Bistro',
                     '+49 30 0000000', 'TABLE-7', 'Window seat', $3)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(concierge_id)
    .bind(ctx.admin_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let clinic_service_id = seed_concierge_service(
        &ctx.pool,
        patient_id,
        medical_provider_id,
        concierge_id,
        ctx.admin_id,
        "Sensitive clinic coordination",
    )
    .await;
    sqlx::query(
        "UPDATE concierge_services
         SET vendor_name = 'Clinic desk', booking_reference = 'CLINIC-1', service_notes = 'Clinical context'
         WHERE id = $1",
    )
    .bind(clinic_service_id)
    .execute(&ctx.pool)
    .await
    .unwrap();
    let bearer = auth_header_for(concierge_id, "concierge");

    let (status, service) = json_request(
        &ctx.app,
        "GET",
        &format!("/api/v1/concierge-services/{direct_service_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{service}");
    assert_eq!(service["title"], "Restaurant dinner");
    assert_eq!(service["vendor_name"], "Synthetic Bistro");
    assert_eq!(service["vendor_contact"], "+49 30 0000000");
    assert_eq!(service["booking_reference"], "TABLE-7");
    assert_eq!(service["service_notes"], "Window seat");

    let (status, updated) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/concierge-services/{direct_service_id}/update"),
        &bearer,
        Some(json!({ "vendor_name": "Synthetic Brasserie", "service_notes": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["vendor_name"], "Synthetic Brasserie");
    assert!(updated["service_notes"].is_null());

    let (status, updated) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/concierge-services/{clinic_service_id}/update"),
        &bearer,
        Some(json!({
            "status": "in_service",
            "vendor_name": null,
            "vendor_contact": null,
            "booking_reference": null,
            "service_notes": null
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["title"], "Service request");
    assert!(updated["vendor_name"].is_null());
    let (vendor_name, booking_reference, service_notes, service_status): (
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    ) = sqlx::query_as(
        "SELECT vendor_name, booking_reference, service_notes, status
         FROM concierge_services WHERE id = $1",
    )
    .bind(clinic_service_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(vendor_name.as_deref(), Some("Clinic desk"));
    assert_eq!(booking_reference.as_deref(), Some("CLINIC-1"));
    assert_eq!(service_notes.as_deref(), Some("Clinical context"));
    assert_eq!(service_status, "in_service");
}

#[tokio::test]
async fn concierge_partner_workflow_rejects_and_redacts_medical_provider() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&ctx.pool, "concierge", &format!("medical-{tag}")).await;
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id, &format!("medical-{tag}")).await;
    let provider_id = seed_provider(&ctx.pool, "medical", &format!("secret-{tag}")).await;
    let service_id = seed_concierge_service(
        &ctx.pool,
        patient_id,
        provider_id,
        concierge_id,
        ctx.admin_id,
        "Sensitive clinic coordination",
    )
    .await;
    let bearer = auth_header_for(concierge_id, "concierge");

    let (status, service) = json_request(
        &ctx.app,
        "GET",
        &format!("/api/v1/concierge-services/{service_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{service}");
    assert_eq!(service["title"], "Service request");
    assert_eq!(service["title_redacted"], true);
    assert!(service["provider_id"].is_null());
    assert!(service["provider_name"].is_null());

    let (status, rejected) = json_request(
        &ctx.app,
        "GET",
        &format!("/api/v1/concierge-services/{service_id}/partner-interactions"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{rejected}");
    assert_eq!(
        rejected["message"],
        "Service has no linked non-medical partner"
    );
    assert!(
        !rejected
            .to_string()
            .contains(&format!("Partner secret-{tag}"))
    );
}

/// Owner decisions 2026-12-19 and 2026-12-20: the concierge reads the name of
/// a service bound to a medical visit and the name of that visit; the notes
/// of the service stay closed and unchangeable, and the other roles without
/// medical data keep the placeholder.
#[tokio::test]
async fn concierge_reads_the_names_of_a_service_on_a_medical_visit_but_not_its_notes() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = Uuid::new_v4().simple().to_string();
    let concierge_id = seed_user(&ctx.pool, "concierge", &format!("visit-{tag}")).await;
    let billing_id = seed_user(&ctx.pool, "billing", &format!("visit-billing-{tag}")).await;
    let patient_id = seed_patient(&ctx.pool, ctx.admin_id, &format!("visit-{tag}")).await;
    let clinic_id = seed_provider(&ctx.pool, "medical", &format!("visit-clinic-{tag}")).await;

    let mut service_ids = Vec::new();
    for (appointment_type, date) in [("medical", "2026-05-11"), ("internal", "2026-05-12")] {
        let appointment_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO appointments (
                   patient_id, provider_id, appointment_type, title, date, status, created_by
               ) VALUES ($1, $2, $3, $4, $5::date, 'confirmed', $6)
               RETURNING id"#,
        )
        .bind(patient_id)
        .bind(clinic_id)
        .bind(appointment_type)
        .bind(format!("Visit {appointment_type} {tag}"))
        .bind(date)
        .bind(ctx.admin_id)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
        let service_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO concierge_services (
                   patient_id, appointment_id, assigned_concierge_id, service_kind, title,
                   service_notes, created_by
               ) VALUES ($1, $2, $3, 'other', $4, 'Clinical context', $5)
               RETURNING id"#,
        )
        .bind(patient_id)
        .bind(appointment_id)
        .bind(concierge_id)
        .bind(format!("Transfer {appointment_type} {tag}"))
        .bind(ctx.admin_id)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
        service_ids.push(service_id);
    }
    let (medical_service_id, internal_service_id) = (service_ids[0], service_ids[1]);
    let concierge = auth_header_for(concierge_id, "concierge");
    let billing = auth_header_for(billing_id, "billing");

    let (status, service) = json_request(
        &ctx.app,
        "GET",
        &format!("/api/v1/concierge-services/{medical_service_id}"),
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{service}");
    assert_eq!(service["title"], format!("Transfer medical {tag}"));
    assert_eq!(service["title_redacted"], false);
    assert_eq!(service["appointment_title"], format!("Visit medical {tag}"));
    assert!(service["service_notes"].is_null(), "{service}");
    assert_eq!(service["details"], json!({}));

    // The notes stay out of the concierge's reach on a write as well.
    let (status, updated) = json_request(
        &ctx.app,
        "POST",
        &format!("/api/v1/concierge-services/{medical_service_id}/update"),
        &concierge,
        Some(json!({ "service_notes": "overwritten" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let stored: Option<String> =
        sqlx::query_scalar("SELECT service_notes FROM concierge_services WHERE id = $1")
            .bind(medical_service_id)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(stored.as_deref(), Some("Clinical context"));

    // The search finds the service by both names, never by its notes.
    for (needle, found) in [
        (format!("Transfer medical {tag}"), true),
        (format!("Visit medical {tag}"), true),
        ("Clinical context".to_string(), false),
    ] {
        let (status, list) = json_request(
            &ctx.app,
            "GET",
            &format!(
                "/api/v1/concierge-services?patient_id={patient_id}&search={}",
                needle.replace(' ', "%20")
            ),
            &concierge,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{list}");
        let rows = list
            .as_array()
            .or_else(|| list["items"].as_array())
            .expect("service list");
        assert_eq!(
            rows.iter()
                .any(|row| row["id"] == medical_service_id.to_string()),
            found,
            "search {needle}: {list}"
        );
    }

    // Any other appointment type outside `non_medical` stays masked for him.
    let (status, service) = json_request(
        &ctx.app,
        "GET",
        &format!("/api/v1/concierge-services/{internal_service_id}"),
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{service}");
    assert_eq!(service["title"], "Service request");
    assert_eq!(service["title_redacted"], true);
    assert!(service["appointment_title"].is_null());

    // Billing keeps the placeholder on the medical visit.
    let (status, service) = json_request(
        &ctx.app,
        "GET",
        &format!("/api/v1/concierge-services/{medical_service_id}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{service}");
    assert_eq!(service["title"], "Service request");
    assert_eq!(service["title_redacted"], true);
    assert!(service["appointment_title"].is_null());
}
