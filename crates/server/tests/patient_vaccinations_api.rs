//! Vaccinations («Impfungen») of the patient's clinical record: CRUD, the
//! per-disease status overview, RBAC like the other clinical sections, the
//! version trail and the transaction-coupled audit rows. Synthetic data only.

use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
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
    .bind(format!("{tag}-{role}@example.com"))
    .bind(format!("{role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by, languages)
           VALUES ($1, 'Synthetic', $2, '1985-03-04', 'diverse', $3, ARRAY['de']::text[])
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("Impf {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn assign(pool: &PgPool, patient_id: Uuid, user_id: Uuid, by: Uuid) {
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(by)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_document(pool: &PgPool, patient_id: Uuid, uploaded_by: Uuid) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, auto_name, original_filename, art, category,
                status, visibility, is_medical, mime_type, file_size,
                version_root_document_id, version_number, uploaded_by
           ) VALUES (
                $1, $2, 'Impfpass', 'impfpass.jpg', 'medical_report', 'medical_vaccination_record',
                'active', 'internal', true, 'image/jpeg', 128,
                $1, 1, $3
           )"#,
    )
    .bind(id)
    .bind(patient_id)
    .bind(uploaded_by)
    .execute(pool)
    .await
    .unwrap();
    id
}

fn overview_status(body: &Value, disease: &str) -> Option<String> {
    body["overview"].as_array().unwrap().iter().find_map(|row| {
        (row["disease"] == disease).then(|| row["status"].as_str().unwrap().to_string())
    })
}

#[tokio::test]
async fn vaccinations_round_trip_with_overview_versions_and_audit() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (ctx.app, ctx.pool, ctx.admin_id);
    let tag = format!("vacc-{}", Uuid::new_v4().simple());
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    assign(&pool, patient_id, manager_id, admin_id).await;
    let manager = bearer(manager_id, "patient_manager");
    let base = format!("/api/v1/patients/{patient_id}/vaccinations");

    // Empty record: no default diseases, no preset status (owner 2026-12-10).
    let (status, body) = json_request(&app, "GET", &base, &manager, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"], json!([]));
    assert_eq!(body["overview"], json!([]));
    assert_eq!(body["updated_at"], Value::Null);

    // Validation.
    for (payload, case) in [
        (
            json!({"disease": "tetanus", "dose_type": "booster"}),
            "no date",
        ),
        (
            json!({"disease": "plague", "dose_type": "booster", "vaccinated_on": "2020-01-01"}),
            "unknown disease",
        ),
        (
            json!({"disease": "other", "dose_type": "booster", "vaccinated_on": "2020-01-01"}),
            "other without name",
        ),
        (
            json!({"disease": "tetanus", "dose_type": "booster", "vaccinated_on": "2999-01-01"}),
            "future",
        ),
        (
            json!({"disease": "tetanus", "dose_type": "booster", "vaccinated_on": "2020-01-01", "next_booster_due": "2019-01-01"}),
            "due before date",
        ),
        (
            json!({"disease": "tetanus", "dose_type": "booster", "vaccinated_on": "2020-01-01", "administered_country": "XX"}),
            "country",
        ),
    ] {
        let (status, body) = json_request(&app, "POST", &base, &manager, Some(payload)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{case}: {body}");
    }

    // A proof of another patient is refused.
    let other_patient = seed_patient(&pool, admin_id, &format!("{tag}-other")).await;
    let foreign_proof = seed_document(&pool, other_patient, admin_id).await;
    let (status, body) = json_request(
        &app,
        "POST",
        &base,
        &manager,
        Some(json!({"disease": "tetanus", "dose_type": "booster", "vaccinated_on": "2020-01-01", "proof_document_id": foreign_proof})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // Create two hepatitis B doses and a tetanus booster with its proof.
    let proof = seed_document(&pool, patient_id, admin_id).await;
    let (status, created) = json_request(
        &app,
        "POST",
        &base,
        &manager,
        Some(json!({
            "disease": "tetanus", "vaccine_name": "Boostrix", "vaccinated_on": "2024-05-02",
            "dose_type": "booster", "lot_number": "AB123", "administered_by": "Praxis Synthetic",
            "administered_country": "de", "source": "vaccination_card",
            "proof_document_id": proof, "next_booster_due": "2034-05-02",
            "note": "Synthetic: keine Reaktion",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let tetanus_id = created["id"].as_str().unwrap().to_string();
    for (on, dose) in [("2023-01-10", "primary_1"), ("2023-02-10", "primary_2")] {
        let (status, body) = json_request(
            &app,
            "POST",
            &base,
            &manager,
            Some(json!({"disease": "hepatitis_b", "vaccinated_on": on, "dose_type": dose})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    let (_, body) = json_request(&app, "GET", &base, &manager, None).await;
    assert_eq!(body["items"].as_array().unwrap().len(), 3, "{body}");
    let tetanus = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == tetanus_id.as_str())
        .unwrap();
    assert_eq!(tetanus["administered_country"], "DE");
    assert_eq!(tetanus["proof_document_id"], proof.to_string());
    assert_eq!(tetanus["proof_document_name"], "Impfpass");
    assert_eq!(
        overview_status(&body, "tetanus").as_deref(),
        Some("vaccinated")
    );
    assert_eq!(
        overview_status(&body, "hepatitis_b").as_deref(),
        Some("incomplete")
    );
    assert!(body["updated_at"].is_string());

    // Edit: the third primary dose completes hepatitis B once it is changed.
    let hep_id = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["dose_type"] == "primary_2")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("{base}/{hep_id}/update"),
        &manager,
        Some(json!({"disease": "hepatitis_b", "vaccinated_on": "2023-08-10", "dose_type": "primary_3"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = json_request(&app, "GET", &base, &manager, None).await;
    assert_eq!(
        overview_status(&body, "hepatitis_b").as_deref(),
        Some("vaccinated")
    );
    let hep = body["overview"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["disease"] == "hepatitis_b")
        .unwrap();
    assert_eq!(hep["required_doses"], 3, "{hep}");
    assert_eq!(hep["primary_done"], 3, "{hep}");

    // The patient reads the overview and the last change in the portal:
    // statuses and dates only, and only diseases on record.
    let patient_user_id = seed_user(&pool, &format!("{tag}-self"), "patient").await;
    assign(&pool, patient_id, patient_user_id, admin_id).await;
    let (status, portal) = json_request(
        &app,
        "GET",
        "/api/v1/me/clinical",
        &bearer(patient_user_id, "patient"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{portal}");
    let rows = portal["vaccination_overview"].as_array().unwrap();
    let diseases = rows
        .iter()
        .map(|row| row["disease"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(diseases, ["tetanus", "hepatitis_b"], "{portal}");
    assert_eq!(rows[0]["status"], "vaccinated");
    assert_eq!(rows[0]["next_booster_due"], "2034-05-02");
    assert_eq!(rows[1]["required_doses"], 3);
    assert!(portal["vaccination_updated_at"].is_string(), "{portal}");
    let text = portal["vaccination_overview"].to_string();
    for hidden in [
        "AB123",
        "Praxis Synthetic",
        "keine Reaktion",
        "Boostrix",
        "computed_status",
    ] {
        assert!(!text.contains(hidden), "{hidden} leaked: {text}");
    }
    assert!(!text.contains(&proof.to_string()));

    // The vaccinating site from our directory: provider and doctor ids, the
    // free texts dropped; an unknown provider or a doctor alone is refused.
    let provider_id: Uuid = sqlx::query_scalar(
        "INSERT INTO providers (name, provider_type) VALUES ($1, 'medical') RETURNING id",
    )
    .bind(format!("Praxis {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let doctor_id: Uuid = sqlx::query_scalar(
        "INSERT INTO provider_doctors (provider_id, name, title) VALUES ($1, 'Synthetisch', 'Dr.') RETURNING id",
    )
    .bind(provider_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    for payload in [
        json!({"disease": "influenza", "vaccinated_on": "2026-10-01", "dose_type": "primary_1", "provider_id": Uuid::new_v4()}),
        json!({"disease": "influenza", "vaccinated_on": "2026-10-01", "dose_type": "primary_1", "doctor_id": doctor_id}),
    ] {
        let (status, body) = json_request(&app, "POST", &base, &manager, Some(payload)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    let (status, created) = json_request(
        &app,
        "POST",
        &base,
        &manager,
        Some(json!({
            "disease": "influenza", "vaccinated_on": "2026-10-01", "dose_type": "primary_1",
            "provider_id": provider_id, "doctor_id": doctor_id,
            "administered_by": "ignored", "administered_doctor": "ignored",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let flu_id = created["id"].as_str().unwrap().to_string();
    let (_, body) = json_request(&app, "GET", &base, &manager, None).await;
    let flu = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == flu_id.as_str())
        .unwrap();
    assert_eq!(flu["provider_id"], provider_id.to_string());
    assert_eq!(flu["provider_name"], format!("Praxis {tag}"));
    assert_eq!(flu["doctor_name"], "Synthetisch");
    assert_eq!(flu["doctor_title"], "Dr.");
    assert_eq!(flu["administered_by"], Value::Null);
    assert_eq!(flu["administered_doctor"], Value::Null);
    // Not from our directory: free-text practice and doctor.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("{base}/{flu_id}/update"),
        &manager,
        Some(json!({
            "disease": "influenza", "vaccinated_on": "2026-10-01", "dose_type": "primary_1",
            "administered_by": "Praxis Extern", "administered_doctor": "Dr. Extern",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = json_request(&app, "GET", &base, &manager, None).await;
    let flu = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == flu_id.as_str())
        .unwrap();
    assert_eq!(flu["provider_id"], Value::Null);
    assert_eq!(flu["administered_by"], "Praxis Extern");
    assert_eq!(flu["administered_doctor"], "Dr. Extern");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("{base}/{flu_id}/delete"),
        &manager,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // An entry of another patient is not found through this patient.
    let ceo_id = seed_user(&pool, &tag, "ceo").await;
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{other_patient}/vaccinations/{hep_id}/update"),
        &bearer(ceo_id, "ceo"),
        Some(json!({"disease": "hepatitis_b", "vaccinated_on": "2023-08-10", "dose_type": "primary_3"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Delete is a soft delete; the last update date moves forward with it.
    let (_, before_delete) = json_request(&app, "GET", &base, &manager, None).await;
    let updated_before =
        chrono::DateTime::parse_from_rfc3339(before_delete["updated_at"].as_str().unwrap())
            .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("{base}/{tetanus_id}/delete"),
        &manager,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = json_request(&app, "GET", &base, &manager, None).await;
    assert_eq!(body["items"].as_array().unwrap().len(), 2);
    let updated_after =
        chrono::DateTime::parse_from_rfc3339(body["updated_at"].as_str().unwrap()).unwrap();
    assert!(
        updated_after > updated_before,
        "{updated_before} -> {updated_after}"
    );
    assert_eq!(overview_status(&body, "tetanus"), None);
    let deleted: bool = sqlx::query_scalar(
        "SELECT deleted_at IS NOT NULL AND deleted_by = $2 FROM patient_vaccinations WHERE id = $1",
    )
    .bind(Uuid::parse_str(&tetanus_id).unwrap())
    .bind(manager_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(deleted);
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("{base}/{tetanus_id}/delete"),
        &manager,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 4 creates + 2 updates + 2 deletes = 8 versions and audit rows.
    let versions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM patient_clinical_versions WHERE patient_id = $1 AND section = 'vaccinations'",
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(versions, 8);
    let audits: Vec<(String, Value)> = sqlx::query_as(
        r#"SELECT action, COALESCE(new_value, old_value, '{}'::jsonb)
           FROM audit_log
           WHERE user_id = $1 AND action LIKE '%patient_vaccination%'
           ORDER BY created_at"#,
    )
    .bind(manager_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let actions = audits
        .iter()
        .map(|(action, _)| action.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        actions,
        [
            "create_patient_vaccination",
            "create_patient_vaccination",
            "create_patient_vaccination",
            "update_patient_vaccination",
            "create_patient_vaccination",
            "update_patient_vaccination",
            "delete_patient_vaccination",
            "delete_patient_vaccination",
        ]
    );
    for (_, value) in &audits {
        let text = value.to_string();
        assert!(!text.contains("Synthetic"), "free text in audit: {text}");
        assert!(!text.contains("Boostrix"), "free text in audit: {text}");
    }
}

#[tokio::test]
async fn vaccinations_follow_the_clinical_record_access_rules() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (ctx.app, ctx.pool, ctx.admin_id);
    let tag = format!("vacc-rbac-{}", Uuid::new_v4().simple());
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let outsider_id = seed_user(&pool, &format!("{tag}-out"), "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    for user in [manager_id, interpreter_id, billing_id] {
        assign(&pool, patient_id, user, admin_id).await;
    }
    let base = format!("/api/v1/patients/{patient_id}/vaccinations");
    let entry =
        json!({"disease": "influenza", "vaccinated_on": "2025-10-01", "dose_type": "primary_1"});

    let (status, created) = json_request(
        &app,
        "POST",
        &base,
        &bearer(manager_id, "patient_manager"),
        Some(entry.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap();

    // Interpreters never see clinical data, assigned or not.
    let interpreter = bearer(interpreter_id, "interpreter");
    let (status, _) = json_request(&app, "GET", &base, &interpreter, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = json_request(&app, "POST", &base, &interpreter, Some(entry.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // An unassigned manager neither reads nor writes.
    let outsider = bearer(outsider_id, "patient_manager");
    let (status, _) = json_request(&app, "GET", &base, &outsider, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("{base}/{id}/delete"),
        &outsider,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Billing does not write clinical entries.
    let billing = bearer(billing_id, "billing");
    for (path, payload) in [
        (base.clone(), entry.clone()),
        (format!("{base}/{id}/update"), entry.clone()),
        (format!("{base}/{id}/delete"), json!({})),
    ] {
        let (status, body) = json_request(&app, "POST", &path, &billing, Some(payload)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "billing POST {path}: {body}");
    }

    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM patient_vaccinations WHERE patient_id = $1 AND deleted_at IS NULL",
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 1);
}

/// The proof goes through the real `/documents/upload` with the form the card
/// sends: stored as an internal medical document of the patient, accepted as
/// the entry's proof, closed to the assigned interpreter.
#[tokio::test]
async fn vaccination_proof_upload_is_an_internal_medical_document() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (ctx.app, ctx.pool, ctx.admin_id);
    let tag = format!("vacc-proof-{}", Uuid::new_v4().simple());
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    assign(&pool, patient_id, manager_id, admin_id).await;
    assign(&pool, patient_id, interpreter_id, admin_id).await;
    let manager = bearer(manager_id, "patient_manager");

    let boundary = format!("----gmed-boundary-{}", Uuid::new_v4().simple());
    let mut body = Vec::new();
    for (name, value) in [
        ("patient_id", patient_id.to_string()),
        ("auto_name", "Impfnachweis · impfpass.pdf".to_string()),
        ("art", "medical_report".to_string()),
        ("category", "medical_vaccination_record".to_string()),
        ("status", "active".to_string()),
        ("visibility", "internal".to_string()),
        ("document_direction", "incoming".to_string()),
    ] {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"impfpass.pdf\"\r\nContent-Type: application/pdf\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(b"%PDF-1.4 synthetic vaccination record");
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/documents/upload")
        .header("Authorization", &manager)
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
    let uploaded: Value = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    assert_eq!(status, StatusCode::OK, "{uploaded}");
    let document_id = Uuid::parse_str(uploaded["id"].as_str().unwrap()).unwrap();

    let (is_medical, visibility, category, owner): (bool, String, Option<String>, Option<Uuid>) =
        sqlx::query_as(
            "SELECT is_medical, visibility, category, patient_id FROM documents WHERE id = $1",
        )
        .bind(document_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(is_medical);
    assert_eq!(visibility, "internal");
    assert_eq!(category.as_deref(), Some("medical_vaccination_record"));
    assert_eq!(owner, Some(patient_id));

    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/vaccinations"),
        &manager,
        Some(json!({"disease": "yellow_fever", "vaccinated_on": "2019-03-01", "dose_type": "primary_1", "source": "medical_certificate", "proof_document_id": document_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &bearer(interpreter_id, "interpreter"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}
