use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

async fn test_context() -> Option<(axum::Router, PgPool, Uuid)> {
    let ctx = support::suite_context(TEST_SECRET).await?;
    Some((ctx.app, ctx.pool, ctx.admin_id))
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
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let payload = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    (status, payload)
}

fn auth_header_for(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

fn unique_tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, $2, $3, $4)
           RETURNING id"#,
    )
    .bind(format!("{tag}-{role}@example.com"))
    .bind("test-password-hash")
    .bind(format!("{role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by, languages)
           VALUES ($1, $2, $3, '1990-01-01', 'diverse', $4, ARRAY['de','en']::text[])
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("First {tag}"))
    .bind(format!("Last {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_provider(pool: &PgPool, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, fachbereich, address_country)
           VALUES ($1, 'medical', $2, 'Cardiology', 'Germany')
           RETURNING id"#,
    )
    .bind(format!("Clinic {tag}"))
    .bind(format!("City {tag}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_doctor(pool: &PgPool, provider_id: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO provider_doctors (provider_id, name, fachbereich)
           VALUES ($1, $2, 'Cardiology')
           RETURNING id"#,
    )
    .bind(provider_id)
    .bind(format!("Dr {tag}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient_assignment(
    pool: &PgPool,
    patient_id: Uuid,
    assigned_user_id: Uuid,
    assigned_by: Uuid,
) {
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)"#,
    )
    .bind(patient_id)
    .bind(assigned_user_id)
    .bind(assigned_by)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn medical_appointments_support_care_path_kind_round_trip_and_filtering() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-care-path-kind");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "appointment_type": "medical",
            "care_path_kind": "preventive",
            "title": format!("Preventive visit {tag}"),
            "date": "2026-08-12",
            "time_start": "08:30",
            "time_end": "09:15",
            "location": "Clinic reception"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let appointment_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["care_path_kind"], "preventive");
    assert_eq!(body["type"], "medical");

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/appointments?care_path_kind=preventive",
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["id"] == appointment_id && item["care_path_kind"] == "preventive")
    );

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": Value::Null,
            "care_path_kind": "control",
            "title": format!("Preventive visit {tag}"),
            "date": "2026-08-12",
            "time_start": "08:30",
            "time_end": "09:15",
            "location": "Clinic reception"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["care_path_kind"], "control");
    // The edited provider + doctor must round-trip into the detail so the edit form
    // can rebind them (regression: provider/doctor showing "not specified" on edit).
    assert_eq!(
        body["provider_id"],
        provider_id.to_string(),
        "edited provider_id must be returned by the appointment detail"
    );
    assert_eq!(
        body["doctor_id"],
        doctor_id.to_string(),
        "edited doctor_id must be returned by the appointment detail"
    );

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/appointments?care_path_kind=control",
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["id"] == appointment_id && item["care_path_kind"] == "control")
    );
}

#[tokio::test]
async fn non_medical_appointments_reject_non_regular_care_path_kind() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-care-path-invalid");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    // Use a non_medical provider so the request reaches the care-path validation
    // (a medical provider would now be rejected first by the provider-type check).
    let provider_id = seed_provider_typed(&pool, &tag, "non_medical").await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "owner_user_id": pm_id,
            "appointment_type": "non_medical",
            "care_path_kind": "preventive",
            "title": format!("Transfer {tag}"),
            "date": "2026-08-13",
            "time_start": "10:00",
            "time_end": "11:00",
            "location": "Airport terminal"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["message"],
        "Only medical appointments can use preventive, control or followup care paths"
    );
}

#[tokio::test]
async fn appointments_accept_ceo_as_owner() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-ceo-owner");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let ceo_id = seed_user(&pool, &tag, "ceo").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": ceo_id,
            "appointment_type": "medical",
            "care_path_kind": "regular",
            "title": format!("CEO-owned visit {tag}"),
            "date": "2026-08-14",
            "time_start": "08:30",
            "time_end": "09:15",
            "location": "Clinic reception"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let appointment_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["owner_user_id"], json!(ceo_id));
    assert_eq!(body["owner_role"], "ceo");
}

async fn seed_provider_typed(pool: &PgPool, tag: &str, provider_type: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, fachbereich, address_country)
           VALUES ($1, $2, $3, 'General', 'Germany')
           RETURNING id"#,
    )
    .bind(format!("Provider {tag}"))
    .bind(provider_type)
    .bind(format!("City {tag}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn create_appointment_rejects_provider_type_mismatch() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appt-provider-type");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let bearer = auth_header_for(admin_id, "ceo");

    // A non_medical provider on a "medical" appointment must be rejected server-side
    // (the frontend filters by type; this is the backstop against a stale provider_id).
    let non_medical_provider = seed_provider_typed(&pool, &tag, "non_medical").await;
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": non_medical_provider,
            "owner_user_id": admin_id,
            "appointment_type": "medical",
            "care_path_kind": "regular",
            "title": format!("Mismatch {tag}"),
            "date": "2026-08-12",
            "time_start": "08:30",
            "time_end": "09:15"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["message"], "Providertyp passt nicht zum Termintyp",
        "{body}"
    );

    // A matching medical provider is accepted.
    let medical_provider = seed_provider_typed(&pool, &format!("{tag}-med"), "medical").await;
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": medical_provider,
            "owner_user_id": admin_id,
            "appointment_type": "medical",
            "care_path_kind": "regular",
            "title": format!("Match {tag}"),
            "date": "2026-08-13",
            "time_start": "08:30",
            "time_end": "09:15"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // The reverse mismatch (medical provider on a non_medical appointment) is also rejected.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": medical_provider,
            "owner_user_id": admin_id,
            "appointment_type": "non_medical",
            "title": format!("Reverse mismatch {tag}"),
            "date": "2026-08-14",
            "time_start": "08:30",
            "time_end": "09:15"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["message"], "Providertyp passt nicht zum Termintyp",
        "{body}"
    );
}

#[tokio::test]
async fn create_appointment_validates_doctor_provider_relationship() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appt-doctor-provider");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_a = seed_provider(&pool, &tag).await;
    let provider_b = seed_provider(&pool, &format!("{tag}-b")).await;
    let doctor_a = seed_doctor(&pool, provider_a, &tag).await;
    let bearer = auth_header_for(admin_id, "ceo");

    // A doctor without a provider is rejected. Uses a non_medical appointment so the
    // medical-requires-provider rule does not fire first — isolating the doctor rule.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &bearer,
        Some(json!({
            "patient_id": patient_id,
            "doctor_id": doctor_a,
            "owner_user_id": admin_id,
            "appointment_type": "non_medical",
            "title": format!("Doctor without provider {tag}"),
            "date": "2026-08-15",
            "time_start": "08:30",
            "time_end": "09:15"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["message"], "doctor_id requires provider_id", "{body}");

    // A doctor that belongs to a different provider is rejected.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_b,
            "doctor_id": doctor_a,
            "owner_user_id": admin_id,
            "appointment_type": "medical",
            "care_path_kind": "regular",
            "title": format!("Doctor wrong provider {tag}"),
            "date": "2026-08-16",
            "time_start": "08:30",
            "time_end": "09:15"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["message"], "Doctor does not belong to provider",
        "{body}"
    );

    // A doctor with its correct provider is accepted.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_a,
            "doctor_id": doctor_a,
            "owner_user_id": admin_id,
            "appointment_type": "medical",
            "care_path_kind": "regular",
            "title": format!("Doctor right provider {tag}"),
            "date": "2026-08-17",
            "time_start": "08:30",
            "time_end": "09:15"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

/// QA T2-31: the search for an interpreter goes to the interpreter team lead
/// assigned to the patient, not to whichever team lead is the oldest.
#[tokio::test]
async fn interpreter_search_task_goes_to_the_patients_team_lead() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interpreter-search-teamlead");
    // An older team lead exists that has nothing to do with the patient.
    let _other_teamlead = seed_user(&pool, &format!("{tag}-other"), "teamlead_interpreter").await;
    let patient_teamlead = seed_user(&pool, &format!("{tag}-own"), "teamlead_interpreter").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, patient_teamlead, admin_id).await;

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &auth_header_for(pm_id, "patient_manager"),
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "owner_user_id": pm_id,
            "appointment_type": "medical",
            "care_path_kind": "regular",
            "title": format!("Visit needing an interpreter {tag}"),
            "date": "2027-03-10",
            "time_start": "09:00",
            "time_end": "10:00",
            "interpreter_needed": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let appointment_id: Uuid = body["id"].as_str().unwrap().parse().unwrap();

    let assignees: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT assigned_to FROM tasks
           WHERE appointment_id = $1
             AND title LIKE 'Подобрать переводчика:%'
             AND deleted_at IS NULL"#,
    )
    .bind(appointment_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(assignees, vec![patient_teamlead]);
}
