use crate::support;

use std::path::Path as FsPath;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";
const TINY_TRANSPARENT_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 8, 29, 99, 248, 255, 255, 255, 127, 0, 9,
    251, 3, 253, 5, 67, 69, 202, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

async fn test_context() -> Option<(axum::Router, PgPool, Uuid, String)> {
    let ctx = support::suite_context(TEST_SECRET).await?;
    let token = jwt::issue_access_token(TEST_SECRET, ctx.admin_id, "ceo", Uuid::new_v4()).ok()?;
    Some((ctx.app, ctx.pool, ctx.admin_id, format!("Bearer {token}")))
}

async fn json_request(
    app: &axum::Router,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(match body {
            Some(v) => Body::from(serde_json::to_vec(&v).unwrap()),
            None => Body::empty(),
        })
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    (status, value)
}

async fn bytes_request(
    app: &axum::Router,
    method: &str,
    path: &str,
    bearer: &str,
) -> (StatusCode, Vec<u8>) {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap()
        .to_vec();
    (status, bytes)
}

/// Extract text from a generated PDF for content assertions. PDF word-wrapping
/// inserts line breaks mid-phrase (so e.g. a label and its value land on
/// separate lines), which `pdf_extract` surfaces as newlines. We collapse every
/// run of whitespace to a single space so `contains(...)` checks assert on
/// content rather than on where the layout happens to wrap.
fn extract_pdf_text(bytes: &[u8]) -> String {
    let raw = pdf_extract::extract_text_from_mem(bytes).unwrap();
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

async fn multipart_upload(
    app: &axum::Router,
    path: &str,
    bearer: &str,
    text_fields: &[(&str, String)],
    file_name: &str,
    mime_type: &str,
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
            "Content-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: {mime_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let req = Request::builder()
        .method("POST")
        .uri(path)
        .header("Authorization", bearer)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    (status, value)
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
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, $2, $3, '1990-01-01', 'diverse', $4)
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

/// A patient under 18: the child consent forms are generated only for a
/// minor (QA 2026-10-12 B2-05).
async fn seed_minor_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    let patient_id = seed_patient(pool, created_by, tag).await;
    make_minor(pool, patient_id).await;
    patient_id
}

async fn make_minor(pool: &PgPool, patient_id: Uuid) {
    sqlx::query("UPDATE patients SET birth_date = DATE '2015-01-01' WHERE id = $1")
        .bind(patient_id)
        .execute(pool)
        .await
        .unwrap();
}

/// Whether the template is one of the child consent forms.
fn is_child_consent_template(template_id: &str) -> bool {
    matches!(
        template_id,
        "consent_data_release_child" | "consent_data_release_single"
    )
}

async fn configure_agency_identity_profile(pool: &PgPool, agency_name: &str, owner_name: &str) {
    for (key, value) in [("agency_name", agency_name), ("agency_care_of", owner_name)] {
        sqlx::query(
            r#"UPDATE system_settings
               SET value = $2::jsonb, updated_at = now()
               WHERE key = $1"#,
        )
        .bind(key)
        .bind(json!(value))
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn configure_patient_label_profile(pool: &PgPool, patient_id: Uuid) {
    sqlx::query(
        r#"UPDATE patients
           SET title = 'Dr.',
               nationality = 'Ukraine',
               residence_country = 'Germany',
               insurance_provider = 'AOK Rheinland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(pool)
    .await
    .unwrap();

    configure_agency_identity_profile(pool, "Configured Label Agency", "Configured Label Owner")
        .await;

    sqlx::query(
        r#"UPDATE system_settings
           SET value = $2::jsonb, updated_at = now()
           WHERE key = $1"#,
    )
    .bind("agency_address")
    .bind(json!("Agency Street 1, 50667 Cologne"))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE system_settings
           SET value = $2::jsonb, updated_at = now()
           WHERE key = $1"#,
    )
    .bind("agency_phone")
    .bind(json!("+49 221 555000"))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE system_settings
           SET value = $2::jsonb, updated_at = now()
           WHERE key = $1"#,
    )
    .bind("agency_email")
    .bind(json!("care@gmed.de"))
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_patient_assignment(
    pool: &PgPool,
    patient_id: Uuid,
    user_id: Uuid,
    assigned_by: Uuid,
) {
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)
           ON CONFLICT (patient_id, user_id)
           DO UPDATE SET revoked_at = NULL, assigned_by = $3, assigned_at = now()"#,
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(assigned_by)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_provider(pool: &PgPool, tag: &str) -> Uuid {
    seed_provider_with_type(pool, tag, "medical").await
}

async fn seed_provider_with_type(pool: &PgPool, tag: &str, provider_type: &str) -> Uuid {
    seed_provider_with_type_and_specialty(pool, tag, provider_type, &format!("Fach {tag}")).await
}

async fn seed_provider_with_type_and_specialty(
    pool: &PgPool,
    tag: &str,
    provider_type: &str,
    specialty: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (
                name, provider_type, address_street, address_city, fachbereich, address_country, phone, email
           )
           VALUES ($1, $2, 'Clinic Street 1', $3, $4, 'Germany', $5, $6)
           RETURNING id"#,
    )
    .bind(format!("Clinic {tag}"))
    .bind(provider_type)
    .bind(format!("City {tag}"))
    .bind(specialty)
    .bind(format!("+49-221-{tag}"))
    .bind(format!("{tag}@clinic.example"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_doctor(pool: &PgPool, provider_id: Uuid, tag: &str) -> Uuid {
    seed_doctor_with_specialty(pool, provider_id, tag, &format!("Fach {tag}")).await
}

async fn seed_doctor_with_specialty(
    pool: &PgPool,
    provider_id: Uuid,
    tag: &str,
    specialty: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO provider_doctors (provider_id, name, fachbereich)
           VALUES ($1, $2, $3)
           RETURNING id"#,
    )
    .bind(provider_id)
    .bind(format!("Doctor {tag}"))
    .bind(specialty)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_appointment(
    pool: &PgPool,
    patient_id: Uuid,
    provider_id: Uuid,
    doctor_id: Uuid,
    created_by: Uuid,
    tag: &str,
) -> Uuid {
    seed_appointment_on(
        pool,
        patient_id,
        provider_id,
        doctor_id,
        created_by,
        tag,
        "2026-04-15",
    )
    .await
}

/// An all-day visit on `date`. Visits of one patient or doctor must not
/// overlap, so a second visit of the same patient needs another day.
async fn seed_appointment_on(
    pool: &PgPool,
    patient_id: Uuid,
    provider_id: Uuid,
    doctor_id: Uuid,
    created_by: Uuid,
    tag: &str,
    date: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO appointments (
                patient_id, provider_id, doctor_id, appointment_type, title, date, status, created_by
           ) VALUES (
                $1, $2, $3, 'medical', $4, $6::date, 'planned', $5
           ) RETURNING id"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(format!("Visit {tag}"))
    .bind(created_by)
    .bind(date)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[allow(clippy::too_many_arguments)]
async fn seed_patient_medication(
    pool: &PgPool,
    patient_id: Uuid,
    doctor_id: Option<Uuid>,
    trade_name: &str,
    ingredient: &str,
    strength: &str,
    morning_dose: &str,
    unit: &str,
    category: &str,
    status: &str,
    reason: &str,
    expiry_date: Option<NaiveDate>,
) {
    sqlx::query(
        r#"INSERT INTO patient_medications (
                patient_id, doctor_id, handelsname, wirkstoff, staerke, form,
                dose_morgens, einheit, category, status, grund, einnahme_bis
           ) VALUES (
                $1, $2, $3, $4, $5, 'Tablette',
                $6, $7, $8, $9, $10, $11
           )"#,
    )
    .bind(patient_id)
    .bind(doctor_id)
    .bind(trade_name)
    .bind(ingredient)
    .bind(strength)
    .bind(morning_dose)
    .bind(unit)
    .bind(category)
    .bind(status)
    .bind(reason)
    .bind(expiry_date)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_framework_contract(
    pool: &PgPool,
    patient_id: Uuid,
    created_by: Uuid,
    tag: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO framework_contracts (
                patient_id, contract_number, signed_at, valid_from, valid_to,
                conditions, status, created_by
           ) VALUES (
                $1, $2, '2026-04-01T09:15:00Z', '2026-04-01', '2026-12-31',
                $3::jsonb, 'signed', $4
           ) RETURNING id"#,
    )
    .bind(patient_id)
    .bind(format!("FC-{tag}"))
    .bind(json!({
        "payment_model": "Advance payment before treatment",
        "language_support": ["Interpreter coordination", "Written follow-up"],
        "termination_notice_days": 14
    }))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_order_with_contract(
    pool: &PgPool,
    patient_id: Uuid,
    contract_id: Uuid,
    created_by: Uuid,
    tag: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO orders (
                order_number, patient_id, contract_id, phase, status, needs_description, created_by
           ) VALUES (
                $1, $2, $3, 'execution', 'active', $4, $5
           ) RETURNING id"#,
    )
    .bind(format!("AUF-{tag}"))
    .bind(patient_id)
    .bind(contract_id)
    .bind(format!("Framework contract scope {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_quote_for_order(pool: &PgPool, order_id: Uuid, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO quotes (
                order_id, quote_number, total_net, total_vat, total_gross,
                status, valid_until, line_items, notes, created_by
           ) VALUES (
                $1, $2, 1200, 228, 1428,
                'sent', '2026-05-20', $3::jsonb, $4, $5
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(format!("KV-{tag}"))
    .bind(json!([
        {
            "description": "Koordination vor stationärer Aufnahme",
            "quantity": "1",
            "unit_price": "750",
            "vat_rate": "19",
            "line_gross": "892.50",
            "notes": "inkl. Vorprüfung der Unterlagen"
        },
        {
            "description": "Dolmetscher- und Begleitservice",
            "quantity": "2",
            "unit_price": "225",
            "vat_rate": "19",
            "line_gross": "535.50"
        }
    ]))
    .bind(format!("Framework contract quote {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient_share_consent(
    pool: &PgPool,
    patient_id: Uuid,
    patient_user_id: Uuid,
    consent_type: &str,
) {
    sqlx::query(
        r#"INSERT INTO consent_records (
                patient_id, user_id, consent_type, granted, granted_at, context
           ) VALUES (
                $1, $2, $3, true, now(), '{}'::jsonb
           )"#,
    )
    .bind(patient_id)
    .bind(patient_user_id)
    .bind(consent_type)
    .execute(pool)
    .await
    .unwrap();
}

/// The stored number of a document.
async fn detail_number(pool: &PgPool, document_id: Uuid) -> String {
    sqlx::query_scalar("SELECT document_number FROM documents WHERE id = $1")
        .bind(document_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// `<prefix>-<YYYYMMDD>-<NNNNNN>`, the one format of new document numbers
/// (QA 2026-10-11 B-19).
fn is_sequential_document_number(number: &str, prefix: &str) -> bool {
    let Some(rest) = number
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('-'))
    else {
        return false;
    };
    let mut parts = rest.split('-');
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(date), Some(sequence), None)
            if date.len() == 8
                && date.chars().all(|c| c.is_ascii_digit())
                && sequence.len() >= 6
                && sequence.chars().all(|c| c.is_ascii_digit())
    )
}

/// The required-document alerts of a patient as the CEO sees them.
async fn required_document_alerts(app: &axum::Router, bearer: &str, patient_id: Uuid) -> Value {
    let (status, body) = json_request(
        app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/document-alerts"),
        bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

/// Whether the rule `key` of the alerts is fulfilled.
fn rule_fulfilled(alerts: &Value, key: &str) -> bool {
    alerts["required_documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rule| rule["key"] == key)
        .unwrap_or_else(|| panic!("rule {key} in {alerts}"))["fulfilled"]
        == true
}

async fn configure_required_patient_documents(pool: &PgPool, value: Value) {
    sqlx::query(
        r#"UPDATE system_settings
           SET value = $2::jsonb, updated_at = now()
           WHERE key = $1"#,
    )
    .bind("required_patient_documents")
    .bind(value)
    .execute(pool)
    .await
    .unwrap();
}

#[allow(clippy::too_many_arguments)]
async fn seed_document(
    pool: &PgPool,
    uploaded_by: Uuid,
    patient_id: Uuid,
    appointment_id: Uuid,
    visibility: &str,
    is_medical: bool,
    art: &str,
    tag: &str,
) -> Uuid {
    let document_id = Uuid::new_v4();
    sqlx::query_scalar(
        r#"INSERT INTO documents (
                id, patient_id, appointment_id, auto_name, original_filename, art, category,
                status, visibility, is_medical, mime_type, file_size, version_root_document_id,
                version_number, uploaded_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                'active', $8, $9, 'application/pdf', 1234, $1,
                1, $10
           ) RETURNING id"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(appointment_id)
    .bind(format!("Document {tag}"))
    .bind(format!("{tag}.pdf"))
    .bind(art)
    .bind("general")
    .bind(visibility)
    .bind(is_medical)
    .bind(uploaded_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_direct_document_rule(
    pool: &PgPool,
    user_id: Uuid,
    role: &str,
    document_id: Uuid,
    capability: &str,
    effect: &str,
    granted_by: Uuid,
) {
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
                user_id, granted_for_role, resource_type, scope_type, resource_id,
                capability, effect, reason, granted_by
           ) VALUES ($1, $2, 'document', 'record', $3, $4, $5, $6, $7)"#,
    )
    .bind(user_id)
    .bind(role)
    .bind(document_id)
    .bind(capability)
    .bind(effect)
    .bind("document ACL integration test")
    .bind(granted_by)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_direct_all_document_upload_rule(
    pool: &PgPool,
    user_id: Uuid,
    role: &str,
    effect: &str,
    granted_by: Uuid,
) {
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
                user_id, granted_for_role, resource_type, scope_type, resource_id,
                capability, effect, reason, granted_by
           ) VALUES ($1, $2, 'document', 'all', NULL, 'upload', $3, $4, $5)"#,
    )
    .bind(user_id)
    .bind(role)
    .bind(effect)
    .bind("document upload ACL integration test")
    .bind(granted_by)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_document_access_profile(
    pool: &PgPool,
    user_id: Uuid,
    role: &str,
    rules: &[(Uuid, &str, &str)],
    assigned_by: Uuid,
    tag: &str,
) {
    let profile_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO staff_access_profiles (name, description, created_by, updated_by)
           VALUES ($1, $2, $3, $3)
           RETURNING id"#,
    )
    .bind(format!("Document ACL {tag}"))
    .bind("document ACL integration test profile")
    .bind(assigned_by)
    .fetch_one(pool)
    .await
    .unwrap();

    sqlx::query("INSERT INTO staff_access_profile_roles (profile_id, role) VALUES ($1, $2)")
        .bind(profile_id)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();

    for (document_id, capability, effect) in rules {
        sqlx::query(
            r#"INSERT INTO staff_access_profile_rules (
                    profile_id, resource_type, scope_type, resource_id,
                    capability, effect, created_by
               ) VALUES ($1, 'document', 'record', $2, $3, $4, $5)"#,
        )
        .bind(profile_id)
        .bind(document_id)
        .bind(capability)
        .bind(effect)
        .bind(assigned_by)
        .execute(pool)
        .await
        .unwrap();
    }

    sqlx::query(
        r#"INSERT INTO staff_access_profile_assignments (
                user_id, profile_id, assigned_for_role, assigned_by
           ) VALUES ($1, $2, $3, $4)"#,
    )
    .bind(user_id)
    .bind(profile_id)
    .bind(role)
    .bind(assigned_by)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_document_translation_request(
    pool: &PgPool,
    document_id: Uuid,
    patient_id: Uuid,
    requested_by: Uuid,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO document_translation_requests (
                document_id, patient_id, requested_language, requested_by
           ) VALUES ($1, $2, 'de', $3)
           RETURNING id"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(requested_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn document_upload_list_get_and_download_work() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-upload");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let (status, body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("appointment_id", appointment_id.to_string()),
            ("auto_name", format!("Arztbrief {tag}")),
            ("art", "arztbrief".to_string()),
            ("category", "medical".to_string()),
            ("status", "active".to_string()),
            ("visibility", "released_internal".to_string()),
            ("is_medical", "true".to_string()),
        ],
        "arztbrief.pdf",
        "application/pdf",
        b"%PDF-test-binary%",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = list_body.as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["id"] == document_id.to_string())
    );

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["appointment_id"], appointment_id.to_string());
    assert_eq!(detail_body["art"], "arztbrief");

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&bytes).contains("%PDF-test-binary%"));
}

#[tokio::test]
async fn document_list_supports_date_clinic_and_origin_filters() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-filters");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let matching_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "internal",
        true,
        "arztbrief",
        &format!("{tag}-matching"),
    )
    .await;
    let wrong_date_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "internal",
        true,
        "arztbrief",
        &format!("{tag}-wrong-date"),
    )
    .await;
    let wrong_context_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "internal",
        true,
        "arztbrief",
        &format!("{tag}-wrong-context"),
    )
    .await;

    sqlx::query(
        r#"UPDATE documents
           SET klinik = $2,
               ursprung = $3,
               created_at = $4::timestamptz
           WHERE id = $1"#,
    )
    .bind(matching_id)
    .bind("Berlin Mitte")
    .bind("patient_portal")
    .bind("2026-04-02T10:00:00Z")
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE documents
           SET klinik = $2,
               ursprung = $3,
               created_at = $4::timestamptz
           WHERE id = $1"#,
    )
    .bind(wrong_date_id)
    .bind("Berlin Mitte")
    .bind("patient_portal")
    .bind("2026-03-28T10:00:00Z")
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE documents
           SET klinik = $2,
               ursprung = $3,
               created_at = $4::timestamptz
           WHERE id = $1"#,
    )
    .bind(wrong_context_id)
    .bind("Cologne West")
    .bind("interpreter_upload")
    .bind("2026-04-02T10:00:00Z")
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!(
            "/api/v1/documents?patient_id={patient_id}&date_from=2026-04-02&date_to=2026-04-02&klinik=Berlin&ursprung=patient_portal"
        ),
        &admin_bearer,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], json!(matching_id));
    assert_eq!(items[0]["klinik"], "Berlin Mitte");
    assert_eq!(items[0]["ursprung"], "patient_portal");
}

#[tokio::test]
async fn document_upload_without_explicit_art_is_auto_classified_from_filename() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-autoclassify");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("appointment_id", appointment_id.to_string()),
            ("status", "active".to_string()),
            ("visibility", "internal".to_string()),
        ],
        &format!("passport-copy-{tag}.pdf"),
        "application/pdf",
        b"%PDF-passport%",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(upload_body["art"], "passport_scan");
    assert_eq!(upload_body["category"], "identity");
    assert_eq!(upload_body["is_medical"], false);
    assert_eq!(upload_body["needs_categorization"], false);

    let document_id = Uuid::parse_str(upload_body["id"].as_str().unwrap()).unwrap();
    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["art"], "passport_scan");
    assert_eq!(detail_body["category"], "identity");
    assert_eq!(detail_body["is_medical"], false);
    assert_eq!(detail_body["needs_categorization"], false);

    let (status, queue_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/intake-queue",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !queue_body
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == document_id.to_string())
    );
}

/// Regression: axum's `Multipart` defaults to a 2 MB request-body limit, so an
/// upload larger than 2 MB was rejected with 413 *before* the handler's own
/// `MAX_FILE_SIZE` (25 MB) check could run. The `/documents/upload` route now
/// raises that limit, so a multi-megabyte file uploaded *without* an explicit
/// name still succeeds and is auto-named from its filename.
#[tokio::test]
async fn large_document_upload_without_name_succeeds_and_is_auto_named() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-large");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    // 3 MB: larger than axum's 2 MB multipart default, smaller than MAX_FILE_SIZE.
    let mut big_pdf = b"%PDF-1.4\n".to_vec();
    big_pdf.resize(3 * 1024 * 1024, b' ');
    let file_name = format!("grosser-scan-{tag}.pdf");

    // Deliberately omit `auto_name`: the name must be formed automatically.
    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("appointment_id", appointment_id.to_string()),
            ("status", "active".to_string()),
            ("visibility", "internal".to_string()),
        ],
        &file_name,
        "application/pdf",
        &big_pdf,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "upload above the 2 MB default must not 413"
    );
    assert_eq!(
        upload_body["file_size"].as_i64(),
        Some(big_pdf.len() as i64)
    );

    let document_id = Uuid::parse_str(upload_body["id"].as_str().unwrap()).unwrap();
    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["auto_name"], file_name);
}

#[tokio::test]
async fn uncategorized_uploads_land_in_document_intake_queue() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-intake");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("appointment_id", appointment_id.to_string()),
            ("auto_name", format!("Misc import {tag}")),
            ("status", "active".to_string()),
            ("visibility", "internal".to_string()),
        ],
        &format!("misc-upload-{tag}.pdf"),
        "application/pdf",
        b"%PDF-misc-upload%",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(upload_body["art"], "uploaded_document");
    assert_eq!(upload_body["needs_categorization"], true);
    assert!(upload_body["classification_suggestion"].is_null());

    let document_id = Uuid::parse_str(upload_body["id"].as_str().unwrap()).unwrap();
    let (status, queue_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/intake-queue",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let queue_items = queue_body.as_array().unwrap();
    let queued_item = queue_items
        .iter()
        .find(|item| item["id"] == document_id.to_string())
        .expect("upload should be visible in intake queue");
    assert_eq!(queued_item["art"], "uploaded_document");
    assert_eq!(queued_item["needs_categorization"], true);
}

async fn intake_queue_contains(app: &axum::Router, bearer: &str, document_id: &str) -> bool {
    let (status, body) =
        json_request(app, "GET", "/api/v1/documents/intake-queue", bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body.as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == document_id)
}

/// Owner decision 2026-09-28: the intake queue is based on a missing category
/// or document type (and draft scans), not on the origin — a classified portal
/// upload leaves the queue.
#[tokio::test]
async fn classified_portal_upload_leaves_the_intake_queue() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("portal-intake");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let patient_bearer = auth_header_for(patient_user_id, "patient");

    let (status, body) = multipart_upload(
        &app,
        "/api/v1/me/documents/upload",
        &patient_bearer,
        &[
            ("upload_kind", "analyses".to_string()),
            ("auto_name", format!("Blood test {tag}")),
        ],
        &format!("blood-{tag}.pdf"),
        "application/pdf",
        b"%PDF-portal-analysis%",
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let document_id = body["id"].as_str().unwrap().to_string();

    // The patient's pick (analysis, lab category) is not a staff classification.
    assert!(intake_queue_contains(&app, &admin_bearer, &document_id).await);
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["ursprung"], "patient_portal");
    assert_eq!(detail["needs_categorization"], true);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &admin_bearer,
        Some(json!({
            "art": "lab_report",
            "category": "lab_analysis",
            "is_medical": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Still a portal upload, but classified: out of the queue.
    let ursprung: Option<String> =
        sqlx::query_scalar("SELECT ursprung FROM documents WHERE id = $1")
            .bind(Uuid::parse_str(&document_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ursprung.as_deref(), Some("patient_portal"));
    assert!(!intake_queue_contains(&app, &admin_bearer, &document_id).await);
}

#[tokio::test]
async fn manual_intake_upload_stays_unlinked_and_skips_text_extraction_until_review() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("manual-intake");

    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[("manual_intake", "true".to_string())],
        &format!("incoming-{tag}.pdf"),
        "application/pdf",
        b"%PDF-manual-intake%",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(upload_body["patient_id"].is_null());
    assert!(upload_body["order_id"].is_null());
    assert!(upload_body["appointment_id"].is_null());
    assert_eq!(upload_body["art"], "uploaded_document");
    assert!(upload_body["category"].is_null());
    assert_eq!(upload_body["auto_naming_status"], "not_queued");
    assert!(upload_body["classification_suggestion"].is_null());

    let document_id = Uuid::parse_str(upload_body["id"].as_str().unwrap()).unwrap();
    let stored = sqlx::query(
        r#"SELECT patient_id, order_id, appointment_id, status, ursprung, source_person,
                  text_extraction_status
           FROM documents
           WHERE id = $1"#,
    )
    .bind(document_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(stored.get::<Option<Uuid>, _>("patient_id").is_none());
    assert!(stored.get::<Option<Uuid>, _>("order_id").is_none());
    assert!(stored.get::<Option<Uuid>, _>("appointment_id").is_none());
    assert_eq!(stored.get::<String, _>("status"), "draft");
    assert_eq!(
        stored.get::<Option<String>, _>("ursprung").as_deref(),
        Some("manual_intake")
    );
    assert!(stored.get::<Option<String>, _>("source_person").is_none());
    assert_eq!(
        stored.get::<String, _>("text_extraction_status"),
        "not_started"
    );

    let naming_jobs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM document_auto_naming_jobs WHERE document_id = $1")
            .bind(document_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(naming_jobs, 0);

    let (status, queue_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/intake-queue",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let queued_item = queue_body
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == document_id.to_string())
        .expect("manual upload should be visible in intake queue");
    assert!(queued_item["patient_id"].is_null());
    assert_eq!(queued_item["status"], "draft");
    assert_eq!(queued_item["ursprung"], "manual_intake");
    assert!(queued_item["classification_suggestion"].is_null());

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &admin_bearer,
        Some(json!({
            "art": "medical_report",
            "category": "medical",
            "status": "active",
            "ursprung": "external_mail"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["message"],
        "Manual intake review requires a patient, order or appointment link"
    );

    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &admin_bearer,
        Some(json!({
            "patient_id": patient_id,
            "art": "medical_report",
            "category": "medical",
            "is_medical": true,
            "status": "active"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, queue_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/intake-queue",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !queue_body
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == document_id.to_string())
    );
}

#[tokio::test]
async fn patient_manager_keeps_own_manual_intake_until_it_is_linked() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("pm-manual-intake");
    let uploader_id = seed_user(&pool, &format!("{tag}-uploader"), "patient_manager").await;
    let uploader = auth_header_for(uploader_id, "patient_manager");
    let colleague_id = seed_user(&pool, &format!("{tag}-colleague"), "patient_manager").await;
    let colleague = auth_header_for(colleague_id, "patient_manager");

    let upload = |bearer: String, name: String| {
        let app = app.clone();
        async move {
            let (status, body) = multipart_upload(
                &app,
                "/api/v1/documents/upload",
                &bearer,
                &[("manual_intake", "true".to_string())],
                &name,
                "application/pdf",
                b"%PDF-scan-station%",
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            Uuid::parse_str(body["id"].as_str().unwrap()).unwrap()
        }
    };
    let in_queue = |bearer: String, document_id: Uuid| {
        let app = app.clone();
        async move {
            let (status, body) =
                json_request(&app, "GET", "/api/v1/documents/intake-queue", &bearer, None).await;
            assert_eq!(status, StatusCode::OK);
            body.as_array()
                .unwrap()
                .iter()
                .any(|item| item["id"] == document_id.to_string())
        }
    };

    let own_scan = upload(uploader.clone(), format!("scan-{tag}.pdf")).await;
    let ceo_scan = upload(admin_bearer.clone(), format!("ceo-scan-{tag}.pdf")).await;

    // The uploader sees, opens and downloads its own unlinked scan ...
    assert!(in_queue(uploader.clone(), own_scan).await);
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{own_scan}"),
        &uploader,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["status"], "draft");
    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{own_scan}/download"),
        &uploader,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&bytes).contains("%PDF-scan-station%"));

    // ... but neither another manager's view of it nor someone else's scan.
    assert!(!in_queue(uploader.clone(), ceo_scan).await);
    assert!(!in_queue(colleague.clone(), own_scan).await);
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{own_scan}"),
        &colleague,
        None,
    )
    .await;
    assert_ne!(status, StatusCode::OK);

    // Review links it to the uploader's patient; from then on the usual
    // patient assignment decides.
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, uploader_id, admin_id).await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{own_scan}/update"),
        &uploader,
        Some(json!({
            "patient_id": patient_id,
            "art": "medical_report",
            "category": "medical",
            "is_medical": true,
            "status": "active"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!in_queue(uploader.clone(), own_scan).await);
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{own_scan}"),
        &uploader,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{own_scan}"),
        &colleague,
        None,
    )
    .await;
    assert_ne!(status, StatusCode::OK);
}

#[tokio::test]
async fn concierge_multipart_upload_requires_all_allow_and_stays_nonmedical_internal() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("concierge-document-upload");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
    let nonmedical_fields = [
        ("patient_id", patient_id.to_string()),
        ("auto_name", format!("Concierge upload {tag}")),
        ("art", "uploaded_document".to_string()),
        ("category", "general".to_string()),
        ("is_medical", "false".to_string()),
        ("visibility", "patient_visible".to_string()),
    ];
    // The documents page asks before it offers «Загрузить» (owner 2026-11-12).
    let upload_access = || {
        let app = &app;
        let bearer = concierge_bearer.clone();
        async move {
            let (status, body) = json_request(
                app,
                "GET",
                "/api/v1/documents/meta/upload-access",
                &bearer,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body["can_upload"].as_bool().unwrap()
        }
    };
    assert!(!upload_access().await);

    let (status, _) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &concierge_bearer,
        &nonmedical_fields,
        &format!("concierge-no-grant-{tag}.pdf"),
        "application/pdf",
        b"%PDF-concierge-no-grant%",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    seed_direct_document_rule(
        &pool,
        concierge_id,
        "concierge",
        Uuid::new_v4(),
        "upload",
        "allow",
        admin_id,
    )
    .await;
    let (status, _) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &concierge_bearer,
        &nonmedical_fields,
        &format!("concierge-record-grant-{tag}.pdf"),
        "application/pdf",
        b"%PDF-concierge-record-grant%",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!upload_access().await);

    seed_direct_all_document_upload_rule(&pool, concierge_id, "concierge", "allow", admin_id).await;
    assert!(upload_access().await);
    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/meta/upload-access",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["can_upload"], true);
    let medical_fields = [
        ("patient_id", patient_id.to_string()),
        ("auto_name", format!("Medical concierge upload {tag}")),
        ("art", "medical_report".to_string()),
        ("category", "medical".to_string()),
        // A forged false flag must not override medical art/category metadata.
        ("is_medical", "false".to_string()),
        ("visibility", "internal".to_string()),
    ];
    let (status, _) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &concierge_bearer,
        &medical_fields,
        &format!("concierge-medical-{tag}.pdf"),
        "application/pdf",
        b"%PDF-concierge-medical%",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, uploaded) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &concierge_bearer,
        &nonmedical_fields,
        &format!("concierge-internal-{tag}.pdf"),
        "application/pdf",
        b"%PDF-concierge-internal%",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = Uuid::parse_str(uploaded["id"].as_str().unwrap()).unwrap();
    let stored = sqlx::query(
        "SELECT visibility, is_medical, uploaded_by, ursprung FROM documents WHERE id = $1",
    )
    .bind(document_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored.get::<String, _>("visibility"), "internal");
    assert!(!stored.get::<bool, _>("is_medical"));
    assert_eq!(stored.get::<Uuid, _>("uploaded_by"), concierge_id);
    assert_eq!(
        stored.get::<Option<String>, _>("ursprung").as_deref(),
        Some("concierge_upload")
    );
}

/// QA 2026-11-13 F-x2: the CEO grants the concierge the non-medical document
/// upload rule through the access API (no 422), the documents page then offers
/// «Загрузить», a non-medical upload works and a medical one stays refused. An
/// all-documents view rule still crosses the medical boundary.
#[tokio::test]
async fn ceo_grants_concierge_non_medical_upload_rule_through_access_api() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("concierge-upload-grant");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/staff-access/users/{concierge_id}/update"),
        &admin_bearer,
        Some(json!({
            "expected_access_revision": 0,
            "profile_id": null,
            "direct_rules": [{
                "resource_type": "document",
                "scope_type": "all",
                "resource_id": null,
                "capability": "view",
                "effect": "allow",
                "reason": "all documents would include medical ones"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["message"],
        "Allow rule crosses an absolute resource access boundary"
    );

    let upload_access = || {
        let app = &app;
        let bearer = concierge_bearer.clone();
        async move {
            let (status, body) = json_request(
                app,
                "GET",
                "/api/v1/documents/meta/upload-access",
                &bearer,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body["can_upload"].as_bool().unwrap()
        }
    };
    assert!(!upload_access().await);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/staff-access/users/{concierge_id}/update"),
        &admin_bearer,
        Some(json!({
            "expected_access_revision": 0,
            "profile_id": null,
            "direct_rules": [{
                "resource_type": "document",
                "scope_type": "all",
                "resource_id": null,
                "capability": "upload",
                "effect": "allow",
                "reason": "concierge files receipts and vouchers"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(upload_access().await);

    let nonmedical_fields = [
        ("patient_id", patient_id.to_string()),
        ("auto_name", format!("Concierge voucher {tag}")),
        ("art", "uploaded_document".to_string()),
        ("category", "general".to_string()),
        ("is_medical", "false".to_string()),
        ("visibility", "internal".to_string()),
    ];
    let (status, uploaded) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &concierge_bearer,
        &nonmedical_fields,
        &format!("concierge-voucher-{tag}.pdf"),
        "application/pdf",
        b"%PDF-concierge-voucher%",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{uploaded}");
    let document_id = Uuid::parse_str(uploaded["id"].as_str().unwrap()).unwrap();
    let is_medical: bool = sqlx::query_scalar("SELECT is_medical FROM documents WHERE id = $1")
        .bind(document_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!is_medical);

    let medical_fields = [
        ("patient_id", patient_id.to_string()),
        ("auto_name", format!("Concierge medical {tag}")),
        ("art", "medical_report".to_string()),
        ("category", "medical".to_string()),
        ("is_medical", "true".to_string()),
        ("visibility", "internal".to_string()),
    ];
    let (status, _) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &concierge_bearer,
        &medical_fields,
        &format!("concierge-medical-grant-{tag}.pdf"),
        "application/pdf",
        b"%PDF-concierge-medical-grant%",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn interpreter_uploads_land_in_teamlead_review_queue_and_teamlead_can_release_them() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("interpreter-doc-review");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let teamlead_id = seed_user(&pool, &tag, "teamlead_interpreter").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;

    seed_patient_assignment(&pool, patient_id, teamlead_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let teamlead_bearer = auth_header_for(teamlead_id, "teamlead_interpreter");

    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &interpreter_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("appointment_id", appointment_id.to_string()),
            ("auto_name", format!("Interpreter findings {tag}")),
            ("notes", "Interpreter uploaded visit findings".to_string()),
        ],
        &format!("befund-{tag}.pdf"),
        "application/pdf",
        b"%PDF-interpreter-findings%",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = Uuid::parse_str(upload_body["id"].as_str().unwrap()).unwrap();
    assert_eq!(
        upload_body["classification_suggestion"]["art"],
        "medical_report"
    );

    let (status, queue_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/intake-queue",
        &teamlead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let queued_item = queue_body
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == document_id.to_string())
        .expect("interpreter upload should be visible in teamlead review queue");
    assert_eq!(queued_item["status"], "draft");
    assert_eq!(queued_item["ursprung"], "interpreter_upload");

    let unassigned_teamlead_id =
        seed_user(&pool, &format!("{tag}-other"), "teamlead_interpreter").await;
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &auth_header_for(unassigned_teamlead_id, "teamlead_interpreter"),
        Some(json!({ "art": "medical_report", "category": "medical", "is_medical": true, "status": "active" })),
    ).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &teamlead_bearer,
        Some(json!({
            "visibility": "released_external"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["message"],
        "Teamlead review may update only document classification fields"
    );

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &teamlead_bearer,
        Some(json!({ "art": "invoice_document", "category": "finance", "is_medical": false, "status": "active" })),
    ).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "Intake review must not grant financial access"
    );

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &teamlead_bearer,
        Some(json!({
            "art": "medical_report",
            "category": "medical",
            "is_medical": true,
            "status": "active",
            "notes": "Reviewed by teamlead"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["art"], "medical_report");
    assert_eq!(detail_body["category"], "medical");
    assert_eq!(detail_body["status"], "active");
    assert_eq!(detail_body["is_medical"], true);
    assert_eq!(detail_body["notes"], "Reviewed by teamlead");

    let (status, queue_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/intake-queue",
        &teamlead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !queue_body
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == document_id.to_string())
    );
}

#[tokio::test]
async fn teamlead_cannot_release_interpreter_upload_without_classification() {
    let Some((app, pool, admin_id, _admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("interpreter-doc-release-guard");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let teamlead_id = seed_user(&pool, &tag, "teamlead_interpreter").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;

    seed_patient_assignment(&pool, patient_id, teamlead_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let teamlead_bearer = auth_header_for(teamlead_id, "teamlead_interpreter");

    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &interpreter_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("appointment_id", appointment_id.to_string()),
            ("auto_name", format!("Interpreter scan {tag}")),
        ],
        &format!("scan-{tag}.pdf"),
        "application/pdf",
        b"%PDF-generic-scan%",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = Uuid::parse_str(upload_body["id"].as_str().unwrap()).unwrap();
    assert_eq!(upload_body["needs_categorization"], true);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &teamlead_bearer,
        Some(json!({
            "status": "active"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["message"],
        "Teamlead release requires document classification fields"
    );
}

#[tokio::test]
async fn document_text_extraction_can_prefill_translation_request_workspace() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-extraction");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("appointment_id", appointment_id.to_string()),
            ("auto_name", format!("Visit summary {tag}")),
            ("art", "medical_report".to_string()),
            ("category", "medical".to_string()),
            ("status", "active".to_string()),
            ("visibility", "released_internal".to_string()),
            ("is_medical", "true".to_string()),
        ],
        &format!("visit-summary-{tag}.txt"),
        "text/plain",
        b"Hallo Befund\nZweite Zeile",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = Uuid::parse_str(upload_body["id"].as_str().unwrap()).unwrap();

    let (status, extraction_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/text-extraction"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(extraction_body["status"], "completed");
    assert_eq!(extraction_body["method"], "text_utf8");
    assert_eq!(extraction_body["has_text"], true);
    assert!(
        extraction_body["extracted_text"]
            .as_str()
            .unwrap_or_default()
            .contains("Hallo Befund")
    );

    let (status, rerun_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/text-extraction/run"),
        &admin_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rerun_body["status"], "completed");

    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &admin_bearer,
        Some(json!({
            "requested_language": "de",
            "note": "Translate the uploaded findings."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        create_body["source_text"]
            .as_str()
            .unwrap_or_default()
            .contains("Hallo Befund")
    );
}

#[tokio::test]
async fn patient_document_without_manual_name_is_queued_and_manual_edit_takes_priority() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-auto-name");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let original_filename = format!("kardio-scan-{tag}.txt");

    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("appointment_id", appointment_id.to_string()),
            ("art", "report".to_string()),
            ("category", "medical".to_string()),
            ("is_medical", "true".to_string()),
        ],
        &original_filename,
        "text/plain",
        b"Klinik fuer Kardiologie\nArztbrief vom 11.11.2020",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(upload_body["auto_naming_status"], "queued");
    let document_id = Uuid::parse_str(upload_body["id"].as_str().unwrap()).unwrap();
    let queued = sqlx::query(
        r#"SELECT status, provisional_auto_name
           FROM document_auto_naming_jobs
           WHERE document_id = $1"#,
    )
    .bind(document_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(queued.get::<String, _>("status"), "queued");
    assert_eq!(
        queued.get::<String, _>("provisional_auto_name"),
        original_filename
    );

    let extraction_status: String =
        sqlx::query_scalar("SELECT text_extraction_status FROM documents WHERE id = $1")
            .bind(document_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(extraction_status, "not_started");

    let manual_name = format!("KARDIO-Arztbrief-manuell-{tag}");
    let (update_status, update_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &admin_bearer,
        Some(json!({
            "auto_name": manual_name,
            "art": "Arztbrief",
            "category": "medical_kardio",
            "status": "active",
            "visibility": "internal",
            "is_medical": true
        })),
    )
    .await;
    assert_eq!(update_status, StatusCode::OK, "{update_body}");
    assert_eq!(update_body["ok"], true);

    let overridden = sqlx::query(
        r#"SELECT status, result
           FROM document_auto_naming_jobs
           WHERE document_id = $1"#,
    )
    .bind(document_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(overridden.get::<String, _>("status"), "completed");
    assert_eq!(
        overridden.get::<serde_json::Value, _>("result")["manual_override"],
        true
    );
    let stored_name: String = sqlx::query_scalar("SELECT auto_name FROM documents WHERE id = $1")
        .bind(document_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored_name, manual_name);
}

#[tokio::test]
async fn image_document_text_extraction_uses_ocr_or_reports_runtime_unavailable() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-image-ocr");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("appointment_id", appointment_id.to_string()),
            ("auto_name", format!("Image scan {tag}")),
            ("art", "medical_report".to_string()),
            ("category", "medical".to_string()),
            ("status", "active".to_string()),
            ("visibility", "released_internal".to_string()),
            ("is_medical", "true".to_string()),
        ],
        &format!("image-scan-{tag}.png"),
        "image/png",
        TINY_TRANSPARENT_PNG,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = Uuid::parse_str(upload_body["id"].as_str().unwrap()).unwrap();

    let (status, extraction_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/text-extraction"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let method = extraction_body["method"].as_str().unwrap_or_default();
    let extraction_status = extraction_body["status"].as_str().unwrap_or_default();
    assert!(
        matches!(method, "windows_ocr" | "tesseract_cli" | "ocr_unavailable"),
        "unexpected extraction method: {method}"
    );
    assert!(
        matches!(extraction_status, "completed" | "unsupported" | "failed"),
        "unexpected extraction status: {extraction_status}"
    );

    let (status, rerun_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/text-extraction/run"),
        &admin_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let rerun_method = rerun_body["method"].as_str().unwrap_or_default();
    let rerun_status = rerun_body["status"].as_str().unwrap_or_default();
    assert!(
        matches!(
            rerun_method,
            "windows_ocr" | "tesseract_cli" | "ocr_unavailable"
        ),
        "unexpected rerun method: {rerun_method}"
    );
    assert!(
        matches!(rerun_status, "completed" | "unsupported" | "failed"),
        "unexpected rerun status: {rerun_status}"
    );

    if rerun_method == "ocr_unavailable" {
        assert_eq!(rerun_status, "unsupported");
    }
}

#[tokio::test]
async fn interpreter_sees_only_released_medical_documents_for_assigned_patient() {
    let Some((app, pool, admin_id, _admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-interpreter");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    // Documents filed on an appointment open for that appointment's interpreter.
    sqlx::query("UPDATE appointments SET interpreter_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(interpreter_id)
        .execute(&pool)
        .await
        .unwrap();
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    let internal_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "internal",
        true,
        "arztbrief",
        &format!("{tag}-internal"),
    )
    .await;
    let released_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &format!("{tag}-released"),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<_> = body
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert!(ids.contains(&released_id.to_string().as_str()));
    assert!(!ids.contains(&internal_id.to_string().as_str()));

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{internal_id}"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A released document of another interpreter's visit of the same patient
    // stays closed: the patient link does not widen the appointment scope.
    let other_interpreter_id = seed_user(&pool, &format!("{tag}-other"), "interpreter").await;
    let other_appointment_id = seed_appointment_on(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("{tag}-other"),
        "2026-04-16",
    )
    .await;
    sqlx::query("UPDATE appointments SET interpreter_id = $2 WHERE id = $1")
        .bind(other_appointment_id)
        .bind(other_interpreter_id)
        .execute(&pool)
        .await
        .unwrap();
    let other_released_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        other_appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &format!("{tag}-other-released"),
    )
    .await;
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.to_string().contains(&other_released_id.to_string()));
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{other_released_id}"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// How the interpreter is linked to the patient: a manager's manual
/// assignment, or the link booking him on a visit grants.
#[derive(Clone, Copy, Debug)]
enum InterpreterPatientLink {
    Manual,
    Booking,
}

/// A patient document filed on no appointment.
async fn seed_unfiled_document(
    pool: &PgPool,
    uploaded_by: Uuid,
    patient_id: Uuid,
    visibility: &str,
    is_medical: bool,
    art: &str,
    tag: &str,
) -> Uuid {
    let document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, auto_name, original_filename, art, category,
                status, visibility, is_medical, mime_type, file_size, version_root_document_id,
                version_number, uploaded_by
           ) VALUES (
                $1, $2, $3, $4, $5, 'general',
                'active', $6, $7, 'application/pdf', 1234, $1,
                1, $8
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(format!("Document {tag}"))
    .bind(format!("{tag}.pdf"))
    .bind(art)
    .bind(visibility)
    .bind(is_medical)
    .bind(uploaded_by)
    .execute(pool)
    .await
    .unwrap();
    document_id
}

fn listed_ids(body: &Value) -> Vec<String> {
    body.as_array()
        .unwrap_or_else(|| panic!("expected a list: {body}"))
        .iter()
        .filter_map(|item| item["id"].as_str().map(str::to_string))
        .collect()
}

/// Owner decision 2026-09-28 ("only what is opened to him"): the patient
/// link — manual or from a booking — does not open the patient's documents.
/// The interpreter sees a document only when it is shared to him, assigned
/// to him for translation, or filed on his own appointment (as the booked
/// interpreter or its owner); the patient manager keeps seeing everything.
async fn assert_interpreter_sees_only_documents_opened_to_him(link: InterpreterPatientLink) {
    let Some((app, pool, admin_id, _admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag(&format!("doc-int-opened-{link:?}").to_lowercase());
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    // Visits of the patient on separate days from today on, so a booking
    // link stays inside the access window.
    let today = gmed_server::app_time::today();
    let day = |offset: u64| {
        (today + chrono::Days::new(offset))
            .format("%Y-%m-%d")
            .to_string()
    };
    let own_visit_id = seed_appointment_on(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("{tag}-own"),
        &day(0),
    )
    .await;
    let owned_visit_id = seed_appointment_on(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("{tag}-owned"),
        &day(1),
    )
    .await;
    let other_visit_id = seed_appointment_on(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("{tag}-other"),
        &day(2),
    )
    .await;

    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    sqlx::query("UPDATE appointments SET interpreter_id = $2 WHERE id = $1")
        .bind(own_visit_id)
        .bind(interpreter_id)
        .execute(&pool)
        .await
        .unwrap();
    // Older data may still name an interpreter as the curator of a visit.
    sqlx::query("UPDATE appointments SET owner_user_id = $2 WHERE id = $1")
        .bind(owned_visit_id)
        .bind(interpreter_id)
        .execute(&pool)
        .await
        .unwrap();
    let source = match link {
        InterpreterPatientLink::Manual => "manual",
        InterpreterPatientLink::Booking => "interpreter_booking",
    };
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by, source)
           VALUES ($1, $2, $3, $4)"#,
    )
    .bind(patient_id)
    .bind(interpreter_id)
    .bind(pm_id)
    .bind(source)
    .execute(&pool)
    .await
    .unwrap();

    // Closed: the patient's documents nobody opened to the interpreter.
    let internal_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "internal",
        false,
        "administrative_appointment_confirmation",
        &format!("{tag}-hotel"),
    )
    .await;
    let portal_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "patient_visible",
        false,
        "patient_information",
        &format!("{tag}-portal"),
    )
    .await;
    let released_medical_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "released_internal",
        true,
        "arztbrief",
        &format!("{tag}-released"),
    )
    .await;
    let other_visit_doc_id = seed_document(
        &pool,
        pm_id,
        patient_id,
        other_visit_id,
        "released_internal",
        false,
        "patient_information",
        &format!("{tag}-other-visit"),
    )
    .await;
    // Unreleased medical findings of his own visit stay closed as before.
    let own_visit_internal_medical_id = seed_document(
        &pool,
        pm_id,
        patient_id,
        own_visit_id,
        "internal",
        true,
        "arztbrief",
        &format!("{tag}-own-internal"),
    )
    .await;

    // Open: shared to him, assigned to him for translation, filed on his visit.
    let shared_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "internal",
        false,
        "administrative_appointment_confirmation",
        &format!("{tag}-shared"),
    )
    .await;
    let translation_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "internal",
        false,
        "administrative_appointment_confirmation",
        &format!("{tag}-translation"),
    )
    .await;
    let own_visit_doc_id = seed_document(
        &pool,
        pm_id,
        patient_id,
        own_visit_id,
        "released_internal",
        true,
        "arztbrief",
        &format!("{tag}-own-visit"),
    )
    .await;
    let owned_visit_doc_id = seed_document(
        &pool,
        pm_id,
        patient_id,
        owned_visit_id,
        "released_internal",
        false,
        "patient_information",
        &format!("{tag}-owned-visit"),
    )
    .await;
    // Also open: his own upload, and the source and the result of a
    // translation request assigned to him, once it is completed too.
    let own_upload_id = seed_unfiled_document(
        &pool,
        interpreter_id,
        patient_id,
        "internal",
        false,
        "administrative_appointment_confirmation",
        &format!("{tag}-own-upload"),
    )
    .await;
    let completed_source_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "internal",
        false,
        "administrative_appointment_confirmation",
        &format!("{tag}-completed-source"),
    )
    .await;
    let completed_result_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "internal",
        false,
        "administrative_appointment_confirmation",
        &format!("{tag}-completed-result"),
    )
    .await;
    // Closed: a completed request of another interpreter.
    let foreign_completed_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "internal",
        false,
        "administrative_appointment_confirmation",
        &format!("{tag}-foreign-completed"),
    )
    .await;
    let colleague_id = seed_user(&pool, &format!("{tag}-colleague"), "interpreter").await;
    let completed_request_id =
        seed_document_translation_request(&pool, completed_source_id, patient_id, pm_id).await;
    sqlx::query(
        r#"UPDATE document_translation_requests
           SET assigned_to = $2, status = 'completed', completed_at = now(),
               translated_document_id = $3
           WHERE id = $1"#,
    )
    .bind(completed_request_id)
    .bind(interpreter_id)
    .bind(completed_result_id)
    .execute(&pool)
    .await
    .unwrap();
    let foreign_request_id =
        seed_document_translation_request(&pool, foreign_completed_id, patient_id, pm_id).await;
    sqlx::query(
        r#"UPDATE document_translation_requests
           SET assigned_to = $2, status = 'completed', completed_at = now()
           WHERE id = $1"#,
    )
    .bind(foreign_request_id)
    .bind(colleague_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{shared_id}/shares"),
        &pm_bearer,
        Some(json!({ "shared_with_user_id": interpreter_id, "channel": "portal" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let assigned_request_id =
        seed_document_translation_request(&pool, translation_id, patient_id, pm_id).await;
    sqlx::query("UPDATE document_translation_requests SET assigned_to = $2 WHERE id = $1")
        .bind(assigned_request_id)
        .bind(interpreter_id)
        .execute(&pool)
        .await
        .unwrap();
    // An open request nobody assigned to him does not open the document.
    let unassigned_request_id =
        seed_document_translation_request(&pool, internal_id, patient_id, pm_id).await;
    // A colleague's request on a document shared to him, with her draft,
    // stays hers.
    let colleague_request_id =
        seed_document_translation_request(&pool, shared_id, patient_id, pm_id).await;
    sqlx::query(
        r#"UPDATE document_translation_requests
           SET assigned_to = $2, status = 'in_progress', translated_text = 'Colleague draft'
           WHERE id = $1"#,
    )
    .bind(colleague_request_id)
    .bind(colleague_id)
    .execute(&pool)
    .await
    .unwrap();

    let closed = [
        internal_id,
        portal_id,
        released_medical_id,
        other_visit_doc_id,
        own_visit_internal_medical_id,
        foreign_completed_id,
    ];
    let open = [
        shared_id,
        translation_id,
        own_visit_doc_id,
        owned_visit_doc_id,
        own_upload_id,
        completed_source_id,
        completed_result_id,
    ];

    for path in [
        format!("/api/v1/documents?patient_id={patient_id}"),
        format!("/api/v1/patients/{patient_id}/documents"),
    ] {
        let (status, body) = json_request(&app, "GET", &path, &interpreter_bearer, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        let mut ids = listed_ids(&body);
        ids.sort();
        let mut expected = open.iter().map(Uuid::to_string).collect::<Vec<_>>();
        expected.sort();
        assert_eq!(ids, expected, "{link:?} interpreter list {path}");

        let (status, body) = json_request(&app, "GET", &path, &pm_bearer, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        let ids = listed_ids(&body);
        for id in closed.iter().chain(open.iter()) {
            assert!(
                ids.contains(&id.to_string()),
                "patient manager lost {id} in {path}"
            );
        }
    }

    for id in closed {
        let (status, _) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{id}"),
            &interpreter_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{link:?} detail of {id}");
        let (status, _) = bytes_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{id}/download"),
            &interpreter_bearer,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{link:?} download of {id}");
    }
    for id in open {
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{id}"),
            &interpreter_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{link:?} detail of {id}: {body}");
        // The seeded rows carry no file: passing the access check ends at the
        // missing file, not at 403.
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{id}/download"),
            &interpreter_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{link:?} download of {id}");
        assert_eq!(body["message"], "Document file is not stored");
    }
    for id in closed.iter().chain(open.iter()) {
        let (status, _) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{id}"),
            &pm_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "patient manager detail of {id}");
    }

    // The translation queue shows him his own requests — open and completed —
    // not the open request on a document he cannot see, nor a colleague's
    // request on a document shared to him.
    let queue = format!(
        "/api/v1/documents/translation-requests?patient_id={patient_id}\
         &status=pending,in_progress,completed"
    );
    let (status, body) = json_request(&app, "GET", &queue, &interpreter_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut ids = listed_ids(&body);
    ids.sort();
    let mut expected = vec![
        assigned_request_id.to_string(),
        completed_request_id.to_string(),
    ];
    expected.sort();
    assert_eq!(ids, expected, "{link:?} interpreter translation queue");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{shared_id}/translation-requests"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(listed_ids(&body).is_empty(), "{body}");

    let (status, body) = json_request(&app, "GET", &queue, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ids = listed_ids(&body);
    for request_id in [
        assigned_request_id,
        unassigned_request_id,
        colleague_request_id,
        completed_request_id,
        foreign_request_id,
    ] {
        assert!(
            ids.contains(&request_id.to_string()),
            "patient manager lost request {request_id}"
        );
    }
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{shared_id}/translation-requests"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(listed_ids(&body), vec![colleague_request_id.to_string()]);
}

#[tokio::test]
async fn manually_assigned_interpreter_sees_only_documents_opened_to_him() {
    assert_interpreter_sees_only_documents_opened_to_him(InterpreterPatientLink::Manual).await;
}

#[tokio::test]
async fn booked_interpreter_sees_only_documents_opened_to_him() {
    assert_interpreter_sees_only_documents_opened_to_him(InterpreterPatientLink::Booking).await;
}

/// QA 2026-11-01 (round 7 BUG-1, BUG-2): identity, GwG and consent papers stay
/// closed to the interpreter and the team lead whatever appointment they hang
/// on, and a translation request does not open them. Only a share or an
/// assignment by name does.
#[tokio::test]
async fn closed_papers_stay_closed_on_an_appointment_and_in_a_translation_request() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-closed-papers");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let visit_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let lead_id = seed_user(&pool, &format!("{tag}-tl"), "teamlead_interpreter").await;
    let lead_bearer = auth_header_for(lead_id, "teamlead_interpreter");
    seed_patient_assignment(&pool, patient_id, lead_id, admin_id).await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    sqlx::query("UPDATE appointments SET interpreter_id = $2 WHERE id = $1")
        .bind(visit_id)
        .bind(interpreter_id)
        .execute(&pool)
        .await
        .unwrap();

    let status_of = |document_id: Uuid, bearer: String| {
        let app = app.clone();
        async move {
            json_request(
                &app,
                "GET",
                &format!("/api/v1/documents/{document_id}"),
                &bearer,
                None,
            )
            .await
            .0
        }
    };

    // On the interpreter's appointment: the translators' paper opens, a closed one not.
    let open_id = seed_document(
        &pool,
        pm_id,
        patient_id,
        visit_id,
        "released_internal",
        false,
        "administrative_appointment_confirmation",
        &format!("{tag}-open"),
    )
    .await;
    assert_eq!(
        status_of(open_id, lead_bearer.clone()).await,
        StatusCode::OK
    );
    assert_eq!(
        status_of(open_id, interpreter_bearer.clone()).await,
        StatusCode::OK
    );
    for art in [
        "payer_identity",
        "payer_funds_proof",
        "representative_identity",
        "representative_authority",
        "passport_scan",
        "gwg_identification",
        "enhanced_due_diligence",
        "lead_self_disclosure",
        "payer_self_disclosure",
        "confidentiality_release",
    ] {
        let closed_id = seed_document(
            &pool,
            pm_id,
            patient_id,
            visit_id,
            "released_internal",
            false,
            art,
            &format!("{tag}-{art}"),
        )
        .await;
        assert_eq!(
            status_of(closed_id, lead_bearer.clone()).await,
            StatusCode::FORBIDDEN,
            "team lead on {art}"
        );
        assert_eq!(
            status_of(closed_id, interpreter_bearer.clone()).await,
            StatusCode::FORBIDDEN,
            "interpreter on {art}"
        );
    }
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        &lead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.to_string().contains(&open_id.to_string()), "{body}");
    assert!(!body.to_string().contains("payer_identity"), "{body}");

    // A translation request opens a plain paper to the team lead, not a closed
    // one, nor its translated result.
    let plain_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "released_internal",
        false,
        "administrative_appointment_confirmation",
        &format!("{tag}-plain"),
    )
    .await;
    seed_document_translation_request(&pool, plain_id, patient_id, pm_id).await;
    assert_eq!(
        status_of(plain_id, lead_bearer.clone()).await,
        StatusCode::OK
    );

    let gwg_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "released_internal",
        false,
        "gwg_identification",
        &format!("{tag}-gwg"),
    )
    .await;
    let gwg_result_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "released_internal",
        false,
        "translation",
        &format!("{tag}-gwg-result"),
    )
    .await;
    let gwg_request_id = seed_document_translation_request(&pool, gwg_id, patient_id, pm_id).await;
    sqlx::query(
        "UPDATE document_translation_requests SET translated_document_id = $2 WHERE id = $1",
    )
    .bind(gwg_request_id)
    .bind(gwg_result_id)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        status_of(gwg_id, lead_bearer.clone()).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        status_of(gwg_result_id, lead_bearer.clone()).await,
        StatusCode::FORBIDDEN
    );
    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/translation-requests",
        &lead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.to_string().contains(&plain_id.to_string()), "{body}");
    assert!(!body.to_string().contains(&gwg_id.to_string()), "{body}");

    // An explicit share or an assignment by name is a decision and opens it.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{gwg_id}/shares"),
        &pm_bearer,
        Some(json!({ "shared_with_user_id": interpreter_id, "channel": "portal" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        status_of(gwg_id, interpreter_bearer.clone()).await,
        StatusCode::OK
    );
    sqlx::query("UPDATE document_translation_requests SET assigned_to = $2 WHERE id = $1")
        .bind(gwg_request_id)
        .bind(interpreter_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        status_of(gwg_id, interpreter_bearer.clone()).await,
        StatusCode::OK
    );

    // QA 2026-11-01, Y1 bug 4: so does a paper of another data class. An
    // internal administrative paper and an invoice stayed closed, the request
    // stuck in progress and the interpreter could not update it.
    for art in ["other", "invoice"] {
        let paper_id = seed_document(
            &pool,
            pm_id,
            patient_id,
            visit_id,
            "internal",
            false,
            art,
            &format!("{tag}-{art}"),
        )
        .await;
        let closed = status_of(paper_id, interpreter_bearer.clone()).await;
        let request_id =
            seed_document_translation_request(&pool, paper_id, patient_id, pm_id).await;
        sqlx::query(
            "UPDATE document_translation_requests
             SET assigned_to = $2, status = 'in_progress' WHERE id = $1",
        )
        .bind(request_id)
        .bind(interpreter_id)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(closed, StatusCode::FORBIDDEN, "{art} before the assignment");
        assert_eq!(
            status_of(paper_id, interpreter_bearer.clone()).await,
            StatusCode::OK,
            "{art} after the assignment"
        );
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/documents/translation-requests/{request_id}/update"),
            &interpreter_bearer,
            Some(json!({ "status": "in_progress", "translated_text": "Text" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{art}: {body}");
    }

    // QA 2026-11-01, Z2: an AML paper stays out of it. An assignment neither
    // opens it nor can be made; the share above is the way.
    for art in ["enhanced_due_diligence", "gwg_identification"] {
        let paper_id = seed_document(
            &pool,
            pm_id,
            patient_id,
            visit_id,
            "internal",
            false,
            art,
            &format!("{tag}-aml-{art}"),
        )
        .await;
        let request_id =
            seed_document_translation_request(&pool, paper_id, patient_id, pm_id).await;
        let assign = |bearer: String| {
            let app = &app;
            async move {
                json_request(
                    app,
                    "POST",
                    &format!("/api/v1/documents/translation-requests/{request_id}/update"),
                    &bearer,
                    Some(json!({ "status": "pending", "assigned_to": interpreter_id })),
                )
                .await
            }
        };
        let (status, body) = assign(pm_bearer.clone()).await;
        assert_eq!(status, StatusCode::CONFLICT, "{art}: {body}");
        assert_eq!(body["error"], "translation_aml_paper_not_assignable");
        // One assigned before this rule stays closed.
        sqlx::query("UPDATE document_translation_requests SET assigned_to = $2 WHERE id = $1")
            .bind(request_id)
            .bind(interpreter_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            status_of(paper_id, interpreter_bearer.clone()).await,
            StatusCode::FORBIDDEN,
            "{art}"
        );
    }
}

/// QA 2026-11-12 A-01: the paged document list says whether older documents
/// follow and hands them out page by page.
#[tokio::test]
async fn paged_document_list_reports_older_documents() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-list-paged");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let mut seeded = Vec::new();
    for index in 0..3 {
        seeded.push(
            seed_unfiled_document(
                &pool,
                admin_id,
                patient_id,
                "internal",
                false,
                "administrative_appointment_confirmation",
                &format!("{tag}-{index}"),
            )
            .await
            .to_string(),
        );
    }
    let page = |offset: usize| {
        let app = &app;
        let bearer = admin_bearer.clone();
        async move {
            json_request(
                app,
                "GET",
                &format!(
                    "/api/v1/documents?patient_id={patient_id}&paged=true&offset={offset}&limit=2"
                ),
                &bearer,
                None,
            )
            .await
        }
    };
    let (status, first) = page(0).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["has_more"], true, "{first}");
    assert_eq!(first["items"].as_array().map(Vec::len), Some(2), "{first}");
    let (status, second) = page(2).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["has_more"], false, "{second}");
    let mut ids = listed_ids(&first["items"]);
    ids.extend(listed_ids(&second["items"]));
    ids.sort();
    seeded.sort();
    assert_eq!(ids, seeded);

    // final-D S3-3: an offset past the cap is refused instead of reading the
    // whole table; the cap itself is still served.
    let (status, at_cap) = page(10_000).await;
    assert_eq!(status, StatusCode::OK, "{at_cap}");
    assert_eq!(at_cap["has_more"], false, "{at_cap}");
    for offset in [10_001_usize, 1_000_000, i64::MAX as usize] {
        let (status, refused) = page(offset).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        assert_eq!(refused["error"], "document_list_offset_too_large");
    }

    // Without `paged` the plain list as before.
    let (status, plain) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{plain}");
    assert_eq!(listed_ids(&plain).len(), 3);
}

/// QA 2026-11-12 A-02, A-03: the interpreter keeps the internal medical
/// translation he filed himself, and a medical document is assigned for
/// translation only to someone who may open it.
#[tokio::test]
async fn medical_translations_go_only_to_people_who_may_open_them() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-medical-translation");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    let concierge_id = seed_user(&pool, &format!("{tag}-con"), "concierge").await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
    let lead_id = seed_user(&pool, &format!("{tag}-tl"), "teamlead_interpreter").await;
    seed_patient_assignment(&pool, patient_id, lead_id, admin_id).await;

    let source_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "released_internal",
        true,
        "arztbrief",
        &format!("{tag}-source"),
    )
    .await;
    let request_id = seed_document_translation_request(&pool, source_id, patient_id, pm_id).await;
    let assign = |assignee: Uuid| {
        let app = &app;
        let bearer = pm_bearer.clone();
        async move {
            json_request(
                app,
                "POST",
                &format!("/api/v1/documents/translation-requests/{request_id}/update"),
                &bearer,
                Some(json!({ "status": "pending", "assigned_to": assignee })),
            )
            .await
        }
    };
    for assignee in [concierge_id, lead_id] {
        let (status, body) = assign(assignee).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["error"], "translation_medical_paper_not_assignable");
    }
    let (status, body) = assign(interpreter_id).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // His own internal medical result stays open to him; the same paper filed
    // by someone else keeps the release rule.
    let own_result_id = seed_unfiled_document(
        &pool,
        interpreter_id,
        patient_id,
        "internal",
        true,
        "translated_document",
        &format!("{tag}-own-result"),
    )
    .await;
    let foreign_result_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "internal",
        true,
        "translated_document",
        &format!("{tag}-foreign-result"),
    )
    .await;
    for (result_id, expected) in [
        (own_result_id, StatusCode::OK),
        (foreign_result_id, StatusCode::FORBIDDEN),
    ] {
        let completed_source_id = seed_unfiled_document(
            &pool,
            pm_id,
            patient_id,
            "released_internal",
            true,
            "arztbrief",
            &format!("{tag}-source-{result_id}"),
        )
        .await;
        let completed_id =
            seed_document_translation_request(&pool, completed_source_id, patient_id, pm_id).await;
        sqlx::query(
            r#"UPDATE document_translation_requests
               SET assigned_to = $2, status = 'completed', completed_at = now(),
                   translated_document_id = $3
               WHERE id = $1"#,
        )
        .bind(completed_id)
        .bind(interpreter_id)
        .bind(result_id)
        .execute(&pool)
        .await
        .unwrap();
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{result_id}"),
            &interpreter_bearer,
            None,
        )
        .await;
        assert_eq!(status, expected, "{result_id}: {body}");
    }
}

/// Owner 2026-11-12: the interpreter opens the unreleased medical source of a
/// translation request assigned to him while it is open, and only that one.
#[tokio::test]
async fn assigned_interpreter_opens_the_unreleased_medical_source_while_open() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-medical-source");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    let source_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "internal",
        true,
        "arztbrief",
        &format!("{tag}-source"),
    )
    .await;
    let other_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "internal",
        true,
        "arztbrief",
        &format!("{tag}-other"),
    )
    .await;
    let request_id = seed_document_translation_request(&pool, source_id, patient_id, pm_id).await;
    let open = |document_id: Uuid| {
        let app = &app;
        let bearer = interpreter_bearer.clone();
        async move {
            json_request(
                app,
                "GET",
                &format!("/api/v1/documents/{document_id}"),
                &bearer,
                None,
            )
            .await
            .0
        }
    };
    assert_eq!(open(source_id).await, StatusCode::FORBIDDEN);

    let set_request = |status: &'static str| {
        let pool = &pool;
        async move {
            sqlx::query(
                "UPDATE document_translation_requests SET assigned_to = $2, status = $3 WHERE id = $1",
            )
            .bind(request_id)
            .bind(interpreter_id)
            .bind(status)
            .execute(pool)
            .await
            .unwrap();
        }
    };
    set_request("in_progress").await;
    assert_eq!(open(source_id).await, StatusCode::OK);
    assert_eq!(open(other_id).await, StatusCode::FORBIDDEN);

    set_request("cancelled").await;
    assert_eq!(open(source_id).await, StatusCode::FORBIDDEN);
}

/// Owner 2026-11-12: the team lead sees every open translation request whose
/// document is not medical or already released, without a patient
/// assignment, and may hand it to a translator; nothing else changes.
#[tokio::test]
async fn teamlead_distributes_open_non_medical_and_released_translations() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-teamlead-queue");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;
    let lead_id = seed_user(&pool, &format!("{tag}-tl"), "teamlead_interpreter").await;
    let lead_bearer = auth_header_for(lead_id, "teamlead_interpreter");

    let mut requests = Vec::new();
    for (visibility, is_medical, name) in [
        ("internal", false, "plain"),
        ("released_internal", true, "released"),
        ("internal", true, "closed"),
    ] {
        let document_id = seed_unfiled_document(
            &pool,
            pm_id,
            patient_id,
            visibility,
            is_medical,
            "arztbrief",
            &format!("{tag}-{name}"),
        )
        .await;
        let request_id =
            seed_document_translation_request(&pool, document_id, patient_id, pm_id).await;
        sqlx::query(
            "UPDATE document_translation_requests SET source_text = 'Befund' WHERE id = $1",
        )
        .bind(request_id)
        .execute(&pool)
        .await
        .unwrap();
        requests.push(request_id);
    }
    let (plain, released, closed) = (requests[0], requests[1], requests[2]);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/translation-requests?patient_id={patient_id}"),
        &lead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let listed = listed_ids(&body);
    assert!(listed.contains(&plain.to_string()), "{body}");
    assert!(listed.contains(&released.to_string()), "{body}");
    assert!(!listed.contains(&closed.to_string()), "{body}");
    for item in body.as_array().unwrap() {
        assert_eq!(item["can_open_document"], false, "{item}");
        assert!(item["source_text"].is_null(), "{item}");
    }

    let update = |request_id: Uuid, body: Value| {
        let app = &app;
        let bearer = lead_bearer.clone();
        async move {
            json_request(
                app,
                "POST",
                &format!("/api/v1/documents/translation-requests/{request_id}/update"),
                &bearer,
                Some(body),
            )
            .await
        }
    };
    // Only the assignee changes; the texts stay closed to him.
    let (status, body) = update(
        plain,
        json!({ "status": "pending", "assigned_to": interpreter_id, "note": "x" }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    // A medical document still goes only to someone who may open it.
    let (status, body) = update(
        released,
        json!({ "status": "pending", "assigned_to": lead_id }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "translation_medical_paper_not_assignable");
    let (status, body) = update(
        released,
        json!({ "status": "in_progress", "assigned_to": interpreter_id }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["assigned_to"], interpreter_id.to_string());
    assert!(body["source_text"].is_null(), "{body}");
    let (status, body) = update(
        plain,
        json!({ "status": "pending", "assigned_to": interpreter_id }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = update(
        closed,
        json!({ "status": "pending", "assigned_to": interpreter_id }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn billing_can_access_financial_documents_but_not_medical_ones() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-billing");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");

    let invoice_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "internal",
        false,
        "invoice",
        &format!("{tag}-invoice"),
    )
    .await;
    let medical_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &format!("{tag}-medical"),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<_> = body
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert!(ids.contains(&invoice_id.to_string().as_str()));
    assert!(!ids.contains(&medical_id.to_string().as_str()));

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{medical_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn explicit_profile_view_selects_nonmedical_document_but_never_medical_content() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-acl-selected");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let concierge_bearer = auth_header_for(concierge_id, "concierge");

    let nonmedical_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "internal",
        false,
        "general",
        &format!("{tag}-nonmedical"),
    )
    .await;
    let medical_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &format!("{tag}-medical"),
    )
    .await;
    seed_document_access_profile(
        &pool,
        concierge_id,
        "concierge",
        &[
            (nonmedical_id, "view", "allow"),
            (medical_id, "view", "allow"),
        ],
        admin_id,
        &tag,
    )
    .await;
    seed_document_translation_request(&pool, nonmedical_id, patient_id, admin_id).await;
    seed_document_translation_request(&pool, medical_id, patient_id, admin_id).await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids = body
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect::<Vec<_>>();
    assert!(ids.contains(&nonmedical_id.to_string().as_str()));
    assert!(!ids.contains(&medical_id.to_string().as_str()));

    let (status, queue) = json_request(
        &app,
        "GET",
        "/api/v1/documents/translation-requests",
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let queued_document_ids = queue
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["document_id"].as_str())
        .collect::<Vec<_>>();
    assert!(queued_document_ids.contains(&nonmedical_id.to_string().as_str()));
    assert!(!queued_document_ids.contains(&medical_id.to_string().as_str()));

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{nonmedical_id}"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{medical_id}"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn explicit_direct_and_profile_view_denies_override_document_shares() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-acl-deny");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let concierge_bearer = auth_header_for(concierge_id, "concierge");

    let profile_denied_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        false,
        "general",
        &format!("{tag}-profile"),
    )
    .await;
    let direct_denied_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        false,
        "general",
        &format!("{tag}-direct"),
    )
    .await;
    for document_id in [profile_denied_id, direct_denied_id] {
        sqlx::query(
            r#"INSERT INTO document_shares (
                    document_id, shared_with_user_id, shared_by, channel
               ) VALUES ($1, $2, $3, 'internal')"#,
        )
        .bind(document_id)
        .bind(concierge_id)
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap();
    }
    seed_document_access_profile(
        &pool,
        concierge_id,
        "concierge",
        &[(profile_denied_id, "view", "deny")],
        admin_id,
        &tag,
    )
    .await;
    seed_direct_document_rule(
        &pool,
        concierge_id,
        "concierge",
        direct_denied_id,
        "view",
        "deny",
        admin_id,
    )
    .await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
    seed_document_translation_request(&pool, profile_denied_id, patient_id, admin_id).await;
    seed_document_translation_request(&pool, direct_denied_id, patient_id, admin_id).await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids = body
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect::<Vec<_>>();
    assert!(!ids.contains(&profile_denied_id.to_string().as_str()));
    assert!(!ids.contains(&direct_denied_id.to_string().as_str()));

    let (status, queue) = json_request(
        &app,
        "GET",
        "/api/v1/documents/translation-requests",
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let queued_document_ids = queue
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["document_id"].as_str())
        .collect::<Vec<_>>();
    assert!(!queued_document_ids.contains(&profile_denied_id.to_string().as_str()));
    assert!(!queued_document_ids.contains(&direct_denied_id.to_string().as_str()));

    for document_id in [profile_denied_id, direct_denied_id] {
        let (status, _) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}"),
            &concierge_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn explicit_document_view_does_not_imply_download_edit_or_use() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-acl-capability");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        false,
        "general",
        &tag,
    )
    .await;
    seed_direct_document_rule(
        &pool,
        concierge_id,
        "concierge",
        document_id,
        "view",
        "allow",
        admin_id,
    )
    .await;

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &concierge_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &concierge_bearer,
        Some(json!({
            "requested_language": "de",
            "note": "must require Use"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &concierge_bearer,
        Some(json!({ "notes": "must require Edit" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn sales_and_it_admin_cannot_access_documents_workspace_or_meta_routes() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = ctx.release_app.clone();
    let pool = ctx.pool.clone();
    let admin_id = ctx.admin_id;
    let tag = unique_tag("doc-deny-surface");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        false,
        "general",
        &format!("{tag}-general"),
    )
    .await;

    for role in ["sales", "it_admin"] {
        let user_id = seed_user(&pool, &format!("{tag}-{role}"), role).await;
        let bearer = auth_header_for(user_id, role);

        for path in [
            "/api/v1/documents",
            "/api/v1/documents/meta/staff",
            "/api/v1/documents/meta/categories",
            "/api/v1/documents/templates",
            &format!("/api/v1/documents/{document_id}"),
        ] {
            let (status, body) = json_request(&app, "GET", path, &bearer, None).await;
            assert_eq!(
                status,
                StatusCode::FORBIDDEN,
                "role {role} must be denied on {path}"
            );
            assert_eq!(body["message"], "Insufficient permissions");
        }
    }
}

#[tokio::test]
async fn document_user_share_can_be_confirmed_and_revoked() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-share");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");

    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        false,
        "invoice",
        &format!("{tag}-invoice"),
    )
    .await;

    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_user_id": billing_id,
            "channel": "email",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let share_id = create_body["id"].as_str().unwrap().to_string();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares/{share_id}/confirm"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_body.as_array().unwrap().len(), 1);
    assert_eq!(list_body[0]["confirmed"], true);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares/{share_id}/revoke"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(list_body[0]["revoked_at"].is_string());
}

#[tokio::test]
async fn provider_document_share_requires_and_persists_cover_message() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-provider-message");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_external",
        false,
        "invoice",
        &format!("{tag}-invoice"),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_provider_id": provider_id,
            "channel": "email",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "Provider shares require a cover message");

    let cover_message = "Bitte diese Unterlagen vor dem Termin medizinisch vorpruefen.";
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_provider_id": provider_id,
            "channel": "email",
            "message": cover_message,
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = list_body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0]["provider_name"].as_str().unwrap(),
        format!("Clinic {tag}")
    );
    assert_eq!(items[0]["message"].as_str().unwrap(), cover_message);
    assert_eq!(items[0]["channel"].as_str().unwrap(), "email");
}

#[tokio::test]
async fn medical_document_share_requires_involved_medical_provider() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-provider-share");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let involved_provider_id =
        seed_provider_with_type(&pool, &format!("{tag}-med"), "medical").await;
    let doctor_id = seed_doctor(&pool, involved_provider_id, &tag).await;
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        involved_provider_id,
        doctor_id,
        admin_id,
        &tag,
    )
    .await;
    let unrelated_provider_id =
        seed_provider_with_type(&pool, &format!("{tag}-other"), "medical").await;

    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_external",
        true,
        "arztbrief",
        &format!("{tag}-arztbrief"),
    )
    .await;

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_provider_id": involved_provider_id,
            "channel": "email",
            "message": "Please review this medical document before treatment.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_provider_id": unrelated_provider_id,
            "channel": "email",
            "message": "This share should fail for an unrelated provider.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("Provider is not involved")
    );
}

#[tokio::test]
async fn provider_share_requires_allowed_official_channel() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-provider-channel");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &format!("{tag}-med"), "medical").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_external",
        true,
        "arztbrief",
        &format!("{tag}-arztbrief"),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_provider_id": provider_id,
            "channel": "whatsapp",
            "message": "This share should fail because the channel is not allowed.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("official registered channel")
    );
}

#[tokio::test]
async fn medical_document_share_requires_matching_provider_specialty() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-provider-specialty");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (
                order_number, patient_id, phase, status, created_by
           ) VALUES (
                $1, $2, 'execution', 'active', $3
           ) RETURNING id"#,
    )
    .bind(format!("AUF-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let cardiology_provider = seed_provider_with_type_and_specialty(
        &pool,
        &format!("{tag}-cardio"),
        "medical",
        "cardiology",
    )
    .await;
    let cardiology_doctor =
        seed_doctor_with_specialty(&pool, cardiology_provider, &tag, "cardiology").await;
    let orthopedics_provider = seed_provider_with_type_and_specialty(
        &pool,
        &format!("{tag}-ortho"),
        "medical",
        "orthopedics",
    )
    .await;
    let orthopedics_doctor =
        seed_doctor_with_specialty(&pool, orthopedics_provider, &tag, "orthopedics").await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        cardiology_provider,
        cardiology_doctor,
        admin_id,
        &tag,
    )
    .await;

    sqlx::query("UPDATE appointments SET order_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, provider_id, doctor_id
           ) VALUES
                ($1, 'Cardiology treatment', 1, 1000, $2, $3),
                ($1, 'Orthopedics consult', 1, 900, $4, $5)"#,
    )
    .bind(order_id)
    .bind(cardiology_provider)
    .bind(cardiology_doctor)
    .bind(orthopedics_provider)
    .bind(orthopedics_doctor)
    .execute(&pool)
    .await
    .unwrap();

    let document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, order_id, appointment_id, auto_name, original_filename,
                art, category, status, visibility, is_medical, mime_type, file_size,
                version_root_document_id, version_number, uploaded_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                'arztbrief', 'medical', 'active', 'released_external', true, 'application/pdf', 1234,
                $1, 1, $7
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(order_id)
    .bind(appointment_id)
    .bind(format!("Doctor letter {tag}"))
    .bind(format!("{tag}-doctor-letter.pdf"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_provider_id": cardiology_provider,
            "channel": "email",
            "message": "Cardiology provider should be allowed.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_provider_id": orthopedics_provider,
            "channel": "email",
            "message": "Orthopedics provider should be blocked on specialty mismatch.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("specialty does not match")
            || body["message"]
                .as_str()
                .unwrap_or_default()
                .contains("Provider is not involved")
    );
}

#[tokio::test]
async fn appointment_linked_document_share_prefers_appointment_provider_over_order_context() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-provider-precedence");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (
                order_number, patient_id, phase, status, created_by
           ) VALUES (
                $1, $2, 'execution', 'active', $3
           ) RETURNING id"#,
    )
    .bind(format!("AUF-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let appointment_provider = seed_provider_with_type_and_specialty(
        &pool,
        &format!("{tag}-apt"),
        "medical",
        "cardiology",
    )
    .await;
    let appointment_doctor =
        seed_doctor_with_specialty(&pool, appointment_provider, &tag, "cardiology").await;
    let other_order_provider = seed_provider_with_type_and_specialty(
        &pool,
        &format!("{tag}-order"),
        "medical",
        "cardiology",
    )
    .await;
    let other_order_doctor =
        seed_doctor_with_specialty(&pool, other_order_provider, &tag, "cardiology").await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        appointment_provider,
        appointment_doctor,
        admin_id,
        &tag,
    )
    .await;

    sqlx::query("UPDATE appointments SET order_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();

    sqlx::query(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, provider_id, doctor_id
           ) VALUES
                ($1, 'Appointment provider treatment', 1, 1000, $2, $3),
                ($1, 'Other order cardiology treatment', 1, 900, $4, $5)"#,
    )
    .bind(order_id)
    .bind(appointment_provider)
    .bind(appointment_doctor)
    .bind(other_order_provider)
    .bind(other_order_doctor)
    .execute(&pool)
    .await
    .unwrap();

    let document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, order_id, appointment_id, auto_name, original_filename,
                art, category, status, visibility, is_medical, mime_type, file_size,
                version_root_document_id, version_number, uploaded_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                'arztbrief', 'medical', 'active', 'released_external', true, 'application/pdf', 1234,
                $1, 1, $7
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(order_id)
    .bind(appointment_id)
    .bind(format!("Doctor letter {tag}"))
    .bind(format!("{tag}-doctor-letter.pdf"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_provider_id": appointment_provider,
            "channel": "email",
            "message": "Appointment provider should be allowed.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_provider_id": other_order_provider,
            "channel": "email",
            "message": "Order-only provider should be blocked when appointment context exists.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("Provider is not involved")
    );
}

#[tokio::test]
async fn patient_email_share_requires_active_channel_consent() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-patient-channel");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;

    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "patient_visible",
        false,
        "invoice",
        &format!("{tag}-invoice"),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_user_id": patient_user_id,
            "channel": "email",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("active consent record")
    );

    seed_patient_share_consent(&pool, patient_id, patient_user_id, "document_share_email").await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_user_id": patient_user_id,
            "channel": "email",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["id"].is_string());
}

#[tokio::test]
async fn bulk_document_share_creates_entries_for_multiple_documents() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-bulk-share");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;

    let first_document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        false,
        "invoice",
        &format!("{tag}-invoice-a"),
    )
    .await;
    let second_document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        false,
        "invoice",
        &format!("{tag}-invoice-b"),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/shares/bulk",
        &admin_bearer,
        Some(json!({
            "document_ids": [first_document_id, second_document_id],
            "shared_with_user_id": billing_id,
            "channel": "email",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["document_count"], 2);
    assert_eq!(body["share_count"], 2);

    let (status, first_shares) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{first_document_id}/shares"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first_shares.as_array().unwrap().len(), 1);

    let (status, second_shares) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{second_document_id}/shares"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second_shares.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn document_translation_requests_can_be_created_and_completed() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("doc-translation");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &tag,
    )
    .await;

    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &admin_bearer,
        Some(json!({
            "requested_language": "xx",
            "note": "Prepare a patient-facing summary."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        create_body["message"],
        "Unknown translation target language"
    );

    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &admin_bearer,
        Some(json!({
            "requested_language": "de-ru",
            "note": "Bilingual marker is not a target language."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        create_body["message"],
        "Unknown translation target language"
    );

    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &admin_bearer,
        Some(json!({
            "requested_language": "de",
            "note": "Prepare a patient-facing German summary."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(create_body["requested_language"], "de");
    assert_eq!(create_body["status"], "pending");
    let request_id = create_body["id"].as_str().unwrap().to_string();

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = list_body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], request_id);

    let (status, update_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/update"),
        &admin_bearer,
        Some(json!({
            "status": "completed",
            "translated_text": "Patient summary in German."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(update_body["status"], "completed");
    assert!(update_body["completed_at"].as_str().is_some());
}

#[tokio::test]
async fn translation_workspace_can_store_source_and_translated_text() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("doc-translation-workspace");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &tag,
    )
    .await;

    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &admin_bearer,
        Some(json!({
            "requested_language": "de",
            "note": "Prepare a patient-safe translation."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let request_id = create_body["id"].as_str().unwrap().to_string();

    let (status, auto_assigned_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/update"),
        &admin_bearer,
        Some(json!({
            "status": "in_progress"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(auto_assigned_body["status"], "in_progress");
    assert_eq!(auto_assigned_body["assigned_to"], admin_id.to_string());
    assert!(auto_assigned_body["assigned_at"].as_str().is_some());

    let (status, preserved_assignee_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/update"),
        &admin_bearer,
        Some(json!({
            "status": "in_progress",
            "source_text": "Hallo Welt"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preserved_assignee_body["assigned_to"], admin_id.to_string());
    assert_eq!(preserved_assignee_body["source_text"], "Hallo Welt");

    let (status, draft_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/update"),
        &admin_bearer,
        Some(json!({
            "status": "in_progress",
            "assigned_to": admin_id,
            "source_language": "de",
            "source_text": "Hallo Welt",
            "translated_text": "Hallo Welt auf Deutsch",
            "note": "Draft saved before completion."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(draft_body["status"], "in_progress");
    assert_eq!(draft_body["source_language"], "de");
    assert_eq!(draft_body["source_text"], "Hallo Welt");
    assert_eq!(draft_body["translated_text"], "Hallo Welt auf Deutsch");
    assert_eq!(draft_body["note"], "Draft saved before completion.");
    assert_eq!(draft_body["assigned_to"], admin_id.to_string());
    assert!(draft_body["translated_at"].as_str().is_some());
    assert!(draft_body["completed_at"].is_null());

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_body[0]["status"], "in_progress");
    assert_eq!(list_body[0]["source_text"], "Hallo Welt");
    assert_eq!(list_body[0]["translated_text"], "Hallo Welt auf Deutsch");
    assert_eq!(list_body[0]["note"], "Draft saved before completion.");
    assert_eq!(list_body[0]["assigned_to"], admin_id.to_string());

    let (status, cleared_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/update"),
        &admin_bearer,
        Some(json!({
            "status": "in_progress",
            "assigned_to": null
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(cleared_body["assigned_to"].is_null());
    assert!(cleared_body["assigned_at"].is_null());
    assert_eq!(cleared_body["source_text"], "Hallo Welt");
    assert_eq!(cleared_body["translated_text"], "Hallo Welt auf Deutsch");

    let (status, cleared_workspace_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/update"),
        &admin_bearer,
        Some(json!({
            "status": "in_progress",
            "note": null,
            "source_language": null,
            "source_text": null,
            "translated_text": null
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(cleared_workspace_body["note"].is_null());
    assert!(cleared_workspace_body["source_language"].is_null());
    assert!(cleared_workspace_body["source_text"].is_null());
    assert!(cleared_workspace_body["translated_text"].is_null());

    let (status, update_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/update"),
        &admin_bearer,
        Some(json!({
            "status": "completed",
            "source_language": "de",
            "source_text": "Hallo Welt",
            "translated_text": "Hallo Welt auf Deutsch",
            "note": "Ready for patient delivery."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(update_body["status"], "completed");
    assert_eq!(update_body["source_language"], "de");
    assert_eq!(update_body["source_text"], "Hallo Welt");
    assert_eq!(update_body["translated_text"], "Hallo Welt auf Deutsch");
    assert!(update_body["translated_at"].as_str().is_some());
    assert!(update_body["completed_at"].as_str().is_some());

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_body[0]["translated_text"], "Hallo Welt auf Deutsch");
}

#[tokio::test]
async fn ceo_assistant_can_review_translation_requests_but_cannot_mutate_them() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("doc-translation-assistant");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &tag,
    )
    .await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");

    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &admin_bearer,
        Some(json!({
            "requested_language": "de",
            "note": "Prepare a patient-facing German summary."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let request_id = create_body["id"].as_str().unwrap().to_string();

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_body.as_array().unwrap().len(), 1);
    assert_eq!(list_body[0]["id"], request_id);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &assistant_bearer,
        Some(json!({
            "requested_language": "uk",
            "note": "Assistant should stay read-only."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Insufficient permissions");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/update"),
        &assistant_bearer,
        Some(json!({
            "status": "completed",
            "translated_text": "Assistant cannot complete translations."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Insufficient permissions");
}

/// The read-only CEO assistant may open the document but neither sees the
/// share trail (recipients, cover message) nor changes it.
#[tokio::test]
async fn ceo_assistant_cannot_view_or_mutate_provider_share_trail() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-share-assistant");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &format!("{tag}-med"), "medical").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_external",
        true,
        "arztbrief",
        &format!("{tag}-arztbrief"),
    )
    .await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");

    let cover_message = "Please review the attached summary for the upcoming visit.";
    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_provider_id": provider_id,
            "channel": "email",
            "message": cover_message,
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let share_id = create_body["id"].as_str().unwrap().to_string();

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_body.as_array().unwrap().len(), 1);
    assert_eq!(list_body[0]["id"], share_id);
    assert_eq!(list_body[0]["provider_name"], format!("Clinic {tag}-med"));
    assert_eq!(list_body[0]["message"], cover_message);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/shares"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(
        !body.to_string().contains(cover_message),
        "the cover message must not leak: {body}"
    );

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &assistant_bearer,
        Some(json!({
            "shared_with_provider_id": provider_id,
            "channel": "email",
            "message": "Assistant mutation should stay blocked.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Insufficient permissions");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares/{share_id}/revoke"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Insufficient permissions");
}

#[tokio::test]
async fn patient_manager_cannot_manage_provider_shares_for_unassigned_documents() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-share-assignment");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &format!("{tag}-med"), "medical").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_external",
        true,
        "arztbrief",
        &format!("{tag}-arztbrief"),
    )
    .await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/shares"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Insufficient permissions");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &pm_bearer,
        Some(json!({
            "shared_with_provider_id": provider_id,
            "channel": "email",
            "message": "Patient manager is not assigned to this patient.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Insufficient permissions");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/shares/bulk",
        &pm_bearer,
        Some(json!({
            "document_ids": [document_id],
            "shared_with_provider_id": provider_id,
            "channel": "email",
            "message": "Bulk sharing should stay assignment-bound.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Insufficient permissions");

    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_provider_id": provider_id,
            "channel": "email",
            "message": "CEO share for revoke regression.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let share_id = create_body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares/{share_id}/revoke"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Insufficient permissions");
}

#[tokio::test]
async fn patient_document_alerts_report_missing_required_documents() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-alerts");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let patient_manager_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, patient_manager_id, admin_id).await;
    let patient_manager_bearer = auth_header_for(patient_manager_id, "patient_manager");

    configure_required_patient_documents(
        &pool,
        json!([
            {
                "key": "passport",
                "label": "Reisepass",
                "art": ["passport_scan"],
                "category": ["identity"]
            },
            {
                "key": "consent_form",
                "label": "Einverständniserklärung",
                "art": ["consent_form"],
                "category": ["consent"]
            }
        ]),
    )
    .await;

    let passport_document = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "internal",
        false,
        "passport_scan",
        &format!("{tag}-passport"),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/document-alerts"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["configured_rule_count"], 2);
    assert_eq!(body["document_pack_complete"], false);
    assert_eq!(body["missing_count"], 1);
    assert_eq!(
        body["missing_documents"][0]["label"],
        "Einverständniserklärung"
    );
    assert_eq!(body["required_documents"][0]["fulfilled"], true);
    assert_eq!(body["required_documents"][1]["fulfilled"], false);
    assert_eq!(
        body["required_documents"][0]["matching_documents"][0]["id"],
        passport_document.to_string()
    );

    seed_direct_document_rule(
        &pool,
        patient_manager_id,
        "patient_manager",
        passport_document,
        "view",
        "deny",
        admin_id,
    )
    .await;
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/document-alerts"),
        &patient_manager_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["required_documents"][0]["fulfilled"], true);
    assert!(
        body["required_documents"][0]["matching_documents"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let _consent_document = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "internal",
        false,
        "consent_form",
        &format!("{tag}-consent"),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/document-alerts"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["document_pack_complete"], true);
    assert_eq!(body["missing_count"], 0);
    assert!(body["missing_documents"].as_array().unwrap().is_empty());
}

/// An interpreter's required-document alerts count only the documents opened
/// to him: a fulfilled rule or a missing count must not reveal a document
/// closed to him (owner decision 2026-09-28).
#[tokio::test]
async fn interpreter_document_alerts_count_only_documents_opened_to_him() {
    let Some((app, pool, admin_id, _admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-alerts-int");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, pm_id).await;
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    // The same rules as `patient_document_alerts_report_missing_required_documents`:
    // the setting is global, so concurrent tests must agree on it.
    configure_required_patient_documents(
        &pool,
        json!([
            {
                "key": "passport",
                "label": "Reisepass",
                "art": ["passport_scan"],
                "category": ["identity"]
            },
            {
                "key": "consent_form",
                "label": "Einverständniserklärung",
                "art": ["consent_form"],
                "category": ["consent"]
            }
        ]),
    )
    .await;
    let passport_id = seed_unfiled_document(
        &pool,
        pm_id,
        patient_id,
        "internal",
        false,
        "passport_scan",
        &format!("{tag}-passport"),
    )
    .await;

    let alerts = format!("/api/v1/patients/{patient_id}/document-alerts");
    let (status, body) = json_request(&app, "GET", &alerts, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["required_documents"][0]["fulfilled"], true);
    assert_eq!(body["missing_count"], 1);

    let (status, body) = json_request(&app, "GET", &alerts, &interpreter_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["required_documents"][0]["fulfilled"], false, "{body}");
    assert!(
        body["required_documents"][0]["matching_documents"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(body["missing_count"], 2);
    assert_eq!(body["document_pack_complete"], false);
    assert_eq!(body["out_of_sync"], false);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{passport_id}/shares"),
        &pm_bearer,
        Some(json!({ "shared_with_user_id": interpreter_id, "channel": "portal" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(&app, "GET", &alerts, &interpreter_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["required_documents"][0]["fulfilled"], true, "{body}");
    assert_eq!(
        body["required_documents"][0]["matching_documents"][0]["id"],
        passport_id.to_string()
    );
    assert_eq!(body["missing_count"], 1);
}

/// QA 2026-10-11 B-06: the required consent form ("Einverständniserklärung")
/// is fulfilled only by a signed consent of the DSGVO family — never by a
/// generated draft, an unsigned copy or a patient sticker. The default rules
/// of the migrations apply. Generated documents get the readable sequential
/// number with their template's prefix (B-19).
#[tokio::test]
async fn required_consent_form_counts_only_a_signed_consent() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("req-consent");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    let alerts = required_document_alerts(&app, &admin_bearer, patient_id).await;
    assert_eq!(alerts["configured_rule_count"], 2, "{alerts}");
    assert!(!rule_fulfilled(&alerts, "passport"), "{alerts}");
    assert!(!rule_fulfilled(&alerts, "consent_form"), "{alerts}");

    // A label sticker is an administrative document, not the consent form.
    let (status, sticker) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "patient_sticker_compact",
            "patient_id": patient_id,
            "status": "active"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sticker}");
    let sticker_number = sticker["document_number"].as_str().unwrap();
    assert!(
        is_sequential_document_number(sticker_number, "ET"),
        "{sticker}"
    );
    let alerts = required_document_alerts(&app, &admin_bearer, patient_id).await;
    assert!(!rule_fulfilled(&alerts, "consent_form"), "{alerts}");

    // The consent as a generated draft does not count, nor once active but
    // unsigned.
    let (status, consent) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "privacy_consents",
            "patient_id": patient_id,
            "language": "de"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{consent}");
    let consent_number = consent["document_number"].as_str().unwrap().to_string();
    assert!(
        is_sequential_document_number(&consent_number, "EW"),
        "{consent}"
    );
    assert_ne!(consent_number, sticker_number);
    let consent_id = Uuid::parse_str(consent["id"].as_str().unwrap()).unwrap();
    let alerts = required_document_alerts(&app, &admin_bearer, patient_id).await;
    assert!(!rule_fulfilled(&alerts, "consent_form"), "{alerts}");

    sqlx::query("UPDATE documents SET status = 'active' WHERE id = $1")
        .bind(consent_id)
        .execute(&pool)
        .await
        .unwrap();
    let alerts = required_document_alerts(&app, &admin_bearer, patient_id).await;
    assert!(!rule_fulfilled(&alerts, "consent_form"), "{alerts}");

    // Signed on paper (the scan is the proof, owner decision 2026-10-11),
    // the consent fulfils the rule.
    let (status, signed) = multipart_upload(
        &app,
        &format!("/api/v1/documents/{consent_id}/paper-signature"),
        &admin_bearer,
        &[],
        "signed-consent.pdf",
        "application/pdf",
        b"%PDF-1.4 signed consent scan",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    let signed_id = signed["document_id"].as_str().unwrap().to_string();
    let alerts = required_document_alerts(&app, &admin_bearer, patient_id).await;
    assert!(rule_fulfilled(&alerts, "consent_form"), "{alerts}");
    let consent_rule = alerts["required_documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rule| rule["key"] == "consent_form")
        .unwrap();
    assert_eq!(consent_rule["matching_documents"][0]["id"], signed_id);
    assert_eq!(alerts["missing_count"], 1, "{alerts}");
}

/// QA 2026-10-11 B-11, B-18: a passport filed under the category tree's
/// "PERS · Reisepass" fulfils the required passport, and so does the
/// identity document a converted lead brings. Choosing the category by hand
/// classifies a portal upload, so it leaves the intake queue.
#[tokio::test]
async fn required_passport_accepts_the_category_tree_and_the_converted_identity_document() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("req-passport");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let patient_bearer = auth_header_for(patient_user_id, "patient");

    let (status, body) = multipart_upload(
        &app,
        "/api/v1/me/documents/upload",
        &patient_bearer,
        &[
            ("upload_kind", "general".to_string()),
            ("auto_name", "Reisepass".to_string()),
        ],
        &format!("reisepass-{tag}.pdf"),
        "application/pdf",
        b"%PDF-portal-passport%",
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let document_id = body["id"].as_str().unwrap().to_string();
    assert!(intake_queue_contains(&app, &admin_bearer, &document_id).await);
    let alerts = required_document_alerts(&app, &admin_bearer, patient_id).await;
    assert!(!rule_fulfilled(&alerts, "passport"), "{alerts}");

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let upload_art = detail["art"].as_str().unwrap().to_string();

    // The edit sheet sends the stored type with the chosen category.
    let (status, updated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &admin_bearer,
        Some(json!({ "art": upload_art, "category": "personal_passport" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["category"], "personal_passport", "{detail}");
    assert_eq!(detail["art"], "personal_passport", "{detail}");
    assert_eq!(detail["needs_categorization"], false, "{detail}");
    assert!(!intake_queue_contains(&app, &admin_bearer, &document_id).await);
    let alerts = required_document_alerts(&app, &admin_bearer, patient_id).await;
    assert!(rule_fulfilled(&alerts, "passport"), "{alerts}");

    // The identity document of a converted lead (type `identity`, category
    // `administrative`) is the patient's passport document as well.
    let converted_patient = seed_patient(&pool, admin_id, &format!("{tag}-conv")).await;
    let identity_document = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, auto_name, original_filename, art, category, status, visibility,
                is_medical, mime_type, file_size, version_root_document_id, version_number,
                uploaded_by
           ) VALUES (
                $1, $2, 'Ausweisdokument', 'identity-scan.pdf', 'identity', 'administrative',
                'active', 'internal', false, 'application/pdf', 1024, $1, 1, $3
           )"#,
    )
    .bind(identity_document)
    .bind(converted_patient)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let alerts = required_document_alerts(&app, &admin_bearer, converted_patient).await;
    assert!(rule_fulfilled(&alerts, "passport"), "{alerts}");
    assert!(!rule_fulfilled(&alerts, "consent_form"), "{alerts}");
}

/// Owner decision 2026-10-11: Concierge and Billing never list, open,
/// download or read the text of a patient's consent document (here a signed
/// Schweigepflichtsentbindung), not even with a record rule; Billing still
/// reads the identity document scan (owner decision 2026-10-06) and the CEO
/// keeps both.
#[tokio::test]
async fn concierge_and_billing_are_refused_consent_documents_but_billing_keeps_id_scans() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("consent-access");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    let mut uploaded = Vec::new();
    for (art, category, name) in [
        (
            "confidentiality_release",
            "consent",
            "Schweigepflichtsentbindung",
        ),
        ("passport_scan", "identity", "Reisepass"),
    ] {
        let (status, body) = multipart_upload(
            &app,
            "/api/v1/documents/upload",
            &admin_bearer,
            &[
                ("patient_id", patient_id.to_string()),
                ("auto_name", format!("{name} {tag}")),
                ("art", art.to_string()),
                ("category", category.to_string()),
                ("status", "active".to_string()),
                ("visibility", "internal".to_string()),
                ("is_medical", "false".to_string()),
            ],
            &format!("{art}-{tag}.pdf"),
            "application/pdf",
            b"%PDF-consent-access%",
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        uploaded.push(Uuid::parse_str(body["id"].as_str().unwrap()).unwrap());
    }
    let (consent_id, passport_id) = (uploaded[0], uploaded[1]);
    sqlx::query(
        r#"UPDATE documents
           SET signed_at = now(), signed_by = $2, compliance_kind = 'confidentiality_release'
           WHERE id = $1"#,
    )
    .bind(consent_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    for role in ["concierge", "billing"] {
        let user_id = seed_user(&pool, &format!("{tag}-{role}"), role).await;
        seed_patient_assignment(&pool, patient_id, user_id, admin_id).await;
        let bearer = auth_header_for(user_id, role);
        // A record rule does not open a consent document for these roles.
        seed_direct_document_rule(&pool, user_id, role, consent_id, "view", "allow", admin_id)
            .await;

        for path in [
            format!("/api/v1/patients/{patient_id}/documents"),
            format!("/api/v1/documents?patient_id={patient_id}"),
        ] {
            let (status, body) = json_request(&app, "GET", &path, &bearer, None).await;
            assert_eq!(status, StatusCode::OK, "{role} {path}: {body}");
            assert!(
                !listed_ids(&body).contains(&consent_id.to_string()),
                "{role} {path}: {body}"
            );
        }
        for path in [
            format!("/api/v1/documents/{consent_id}"),
            format!("/api/v1/documents/{consent_id}/text-extraction"),
        ] {
            let (status, body) = json_request(&app, "GET", &path, &bearer, None).await;
            assert!(
                matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
                "{role} {path}: {status} {body}"
            );
        }
        let (status, _) = bytes_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{consent_id}/download"),
            &bearer,
        )
        .await;
        assert!(
            matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
            "{role} download: {status}"
        );

        if role == "billing" {
            let (status, body) = json_request(
                &app,
                "GET",
                &format!("/api/v1/documents/{passport_id}"),
                &bearer,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "billing ID scan: {body}");
            let (status, _) = bytes_request(
                &app,
                "GET",
                &format!("/api/v1/documents/{passport_id}/download"),
                &bearer,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "billing ID scan download");
            let (status, body) = json_request(
                &app,
                "GET",
                &format!("/api/v1/patients/{patient_id}/documents"),
                &bearer,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert!(
                listed_ids(&body).contains(&passport_id.to_string()),
                "{body}"
            );
        }
    }

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{consent_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "CEO: {body}");
}

/// Owner decision 2026-11-10 (QA D-15): the evidence of where a lead's or a
/// payer's money comes from is GwG evidence, although it is filed under
/// "finance". Billing neither lists, opens nor downloads it; the identity
/// scan stays open to Billing (owner decision 2026-10-06) and the CEO keeps
/// everything.
#[tokio::test]
async fn billing_is_refused_the_proofs_of_the_source_of_funds_but_keeps_id_scans() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("funds-proof-access");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    // Uploaded as plain identity scans, then filed as the proofs the lead's
    // cabinet, the payer's link and the due-diligence form store.
    let mut uploaded = Vec::new();
    for name in ["self", "payer", "staff", "passport"] {
        let (status, body) = multipart_upload(
            &app,
            "/api/v1/documents/upload",
            &admin_bearer,
            &[
                ("patient_id", patient_id.to_string()),
                ("auto_name", format!("Nachweis {name} {tag}")),
                ("art", "passport_scan".to_string()),
                ("category", "identity".to_string()),
                ("status", "active".to_string()),
                ("visibility", "internal".to_string()),
                ("is_medical", "false".to_string()),
            ],
            &format!("{name}-{tag}.pdf"),
            "application/pdf",
            b"%PDF-funds-proof-access%",
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        uploaded.push(Uuid::parse_str(body["id"].as_str().unwrap()).unwrap());
    }
    let passport_id = uploaded[3];
    let proofs = [
        (uploaded[0], "self_funds_proof"),
        (uploaded[1], "payer_funds_proof"),
        (uploaded[2], "aml_asset_origin_evidence"),
    ];
    for (document_id, art) in proofs {
        sqlx::query("UPDATE documents SET art = $2, category = 'finance' WHERE id = $1")
            .bind(document_id)
            .bind(art)
            .execute(&pool)
            .await
            .unwrap();
    }

    let billing_id = seed_user(&pool, &format!("{tag}-billing"), "billing").await;
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let bearer = auth_header_for(billing_id, "billing");
    for path in [
        format!("/api/v1/patients/{patient_id}/documents"),
        format!("/api/v1/documents?patient_id={patient_id}"),
    ] {
        let (status, body) = json_request(&app, "GET", &path, &bearer, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        let listed = listed_ids(&body);
        for (document_id, art) in proofs {
            assert!(
                !listed.contains(&document_id.to_string()),
                "billing lists {art} in {path}: {body}"
            );
        }
        assert!(listed.contains(&passport_id.to_string()), "{path}: {body}");
    }
    for (document_id, art) in proofs {
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}"),
            &bearer,
            None,
        )
        .await;
        assert!(
            matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
            "billing opens {art}: {status} {body}"
        );
        let (status, _) = bytes_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}/download"),
            &bearer,
        )
        .await;
        assert!(
            matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
            "billing downloads {art}: {status}"
        );

        // The CEO keeps the evidence.
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}"),
            &admin_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "CEO on {art}: {body}");
    }
    let (status, _) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{passport_id}/download"),
        &bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "billing ID scan download");
}

/// The translation of a consent document is a consent document too (owner
/// decision 2026-10-11): Concierge and Billing neither list, open nor
/// download it, in any of its versions; the translation of another document
/// stays as it was, and the CEO keeps both.
#[tokio::test]
async fn concierge_and_billing_are_refused_the_translation_of_a_consent_document() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("consent-translation-access");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let mut uploaded = Vec::new();
    // The translations are released to the patient: without the consent rule
    // Concierge and Billing would read them (general documents).
    for (art, category, name, visibility) in [
        (
            "confidentiality_release",
            "consent",
            "Schweigepflichtsentbindung",
            "internal",
        ),
        (
            "translated_document",
            "translation",
            "Translation RU v1",
            "patient_visible",
        ),
        (
            "translated_document",
            "translation",
            "Translation RU v2",
            "patient_visible",
        ),
        (
            "terminbestaetigung",
            "administrative",
            "Terminbestätigung",
            "patient_visible",
        ),
        (
            "translated_document",
            "translation",
            "Translation RU Termin",
            "patient_visible",
        ),
        (
            "translated_document",
            "translation",
            "Translation DE of the RU translation",
            "patient_visible",
        ),
    ] {
        let (status, body) = multipart_upload(
            &app,
            "/api/v1/documents/upload",
            &admin_bearer,
            &[
                ("patient_id", patient_id.to_string()),
                ("auto_name", format!("{name} {tag}")),
                ("art", art.to_string()),
                ("category", category.to_string()),
                ("status", "active".to_string()),
                ("visibility", visibility.to_string()),
                ("is_medical", "false".to_string()),
            ],
            &format!("{art}-{tag}.pdf"),
            "application/pdf",
            b"%PDF-consent-translation%",
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        uploaded.push(Uuid::parse_str(body["id"].as_str().unwrap()).unwrap());
    }
    let (consent_id, translation_v1, translation_v2, appointment_letter, letter_translation) = (
        uploaded[0],
        uploaded[1],
        uploaded[2],
        uploaded[3],
        uploaded[4],
    );
    // A translation of the translation (made from its first version).
    let second_translation = uploaded[5];
    let mut staff = Vec::new();
    for role in ["concierge", "billing"] {
        let user_id = seed_user(&pool, &format!("{tag}-{role}"), role).await;
        seed_patient_assignment(&pool, patient_id, user_id, admin_id).await;
        let bearer = auth_header_for(user_id, role);
        // Before the link the role reads the translation like any released
        // general document.
        for translation in [translation_v2, second_translation] {
            let (status, body) = json_request(
                &app,
                "GET",
                &format!("/api/v1/documents/{translation}"),
                &bearer,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{role} before the link: {body}");
        }
        // Whether the role opens the letter's translation before it is linked.
        let (letter_status, _) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{letter_translation}"),
            &bearer,
            None,
        )
        .await;
        staff.push((role, bearer, letter_status));
    }

    // The second version replaces the first; the stored translation links the
    // latest one, the translation request the letter's translation.
    sqlx::query(
        r#"UPDATE documents
           SET version_root_document_id = $2, replaces_document_id = $2, version_number = 2
           WHERE id = $1"#,
    )
    .bind(translation_v2)
    .bind(translation_v1)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO document_translations (
                document_id, target_language, provider, translated_text,
                translated_document_id, created_by
           ) VALUES ($1, 'ru', 'manual', 'Освобождение от тайны', $2, $3)"#,
    )
    .bind(consent_id)
    .bind(translation_v2)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO document_translations (
                document_id, target_language, provider, translated_text,
                translated_document_id, created_by
           ) VALUES ($1, 'de', 'manual', 'Schweigepflichtentbindung', $2, $3)"#,
    )
    .bind(translation_v1)
    .bind(second_translation)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO document_translation_requests (
                document_id, patient_id, requested_language, requested_by, status,
                translated_text, translated_document_id
           ) VALUES ($1, $2, 'ru', $3, 'completed', 'Подтверждение записи', $4)"#,
    )
    .bind(appointment_letter)
    .bind(patient_id)
    .bind(admin_id)
    .bind(letter_translation)
    .execute(&pool)
    .await
    .unwrap();

    for (role, bearer, letter_status_before) in staff {
        for path in [
            format!("/api/v1/patients/{patient_id}/documents"),
            format!("/api/v1/documents?patient_id={patient_id}&include_archived_versions=true"),
        ] {
            let (status, body) = json_request(&app, "GET", &path, &bearer, None).await;
            assert_eq!(status, StatusCode::OK, "{role} {path}: {body}");
            let listed = listed_ids(&body);
            for translation in [translation_v1, translation_v2, second_translation] {
                assert!(
                    !listed.contains(&translation.to_string()),
                    "{role} {path} lists {translation}: {body}"
                );
            }
        }
        for translation in [translation_v1, translation_v2, second_translation] {
            let (status, body) = json_request(
                &app,
                "GET",
                &format!("/api/v1/documents/{translation}"),
                &bearer,
                None,
            )
            .await;
            assert!(
                matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
                "{role} opens {translation}: {status} {body}"
            );
            let (status, _) = bytes_request(
                &app,
                "GET",
                &format!("/api/v1/documents/{translation}/download"),
                &bearer,
            )
            .await;
            assert!(
                matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
                "{role} downloads {translation}: {status}"
            );
        }
        // The translation of another document is not a consent document:
        // linking it changes nothing for the role.
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{letter_translation}"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(
            status, letter_status_before,
            "{role}: the letter's translation: {body}"
        );
    }

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{translation_v2}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "CEO: {body}");
}

/// Owner decision 2026-10-11 (QA 2026-10-12 B2-06): the CEO assistant reads
/// every document of a patient — released or not, identity scans uploaded by
/// staff and in the portal, internal and imported medical documents, the
/// patient's medical portal upload — in both lists and as a download; it
/// changes none of them.
#[tokio::test]
async fn ceo_assistant_reads_every_patient_document_read_only() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-ceo-assistant");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");
    let patient_user_id = seed_user(&pool, &format!("{tag}-portal"), "patient").await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let patient_bearer = auth_header_for(patient_user_id, "patient");

    let released_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &format!("{tag}-released"),
    )
    .await;

    // Staff uploads with a stored file: an internal doctor letter, an internal
    // non-medical report and a passport scan.
    let mut staff_uploads = Vec::new();
    for (art, category, is_medical, file) in [
        ("arztbrief", "medical", "true", "arztbrief"),
        (
            "internal_report",
            "administrative",
            "false",
            "internal-report",
        ),
        ("passport_scan", "identity", "false", "reisepass"),
    ] {
        let (status, body) = multipart_upload(
            &app,
            "/api/v1/documents/upload",
            &admin_bearer,
            &[
                ("patient_id", patient_id.to_string()),
                ("auto_name", format!("{file} {tag}")),
                ("art", art.to_string()),
                ("category", category.to_string()),
                ("status", "active".to_string()),
                ("visibility", "internal".to_string()),
                ("is_medical", is_medical.to_string()),
            ],
            &format!("{file}-{tag}.pdf"),
            "application/pdf",
            b"%PDF-assistant-reads%",
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{art}: {body}");
        staff_uploads.push(Uuid::parse_str(body["id"].as_str().unwrap()).unwrap());
    }
    // The patient's own uploads in the portal: an identity document and a
    // medical finding.
    let mut portal_uploads = Vec::new();
    for (kind, file) in [("general", "reisepass"), ("conclusion", "befund")] {
        let (status, body) = multipart_upload(
            &app,
            "/api/v1/me/documents/upload",
            &patient_bearer,
            &[
                ("upload_kind", kind.to_string()),
                ("auto_name", format!("{file} {tag}")),
            ],
            &format!("{file}-portal-{tag}.pdf"),
            "application/pdf",
            b"%PDF-portal-upload%",
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{kind}: {body}");
        portal_uploads.push(Uuid::parse_str(body["id"].as_str().unwrap()).unwrap());
    }

    let every_document: Vec<Uuid> = std::iter::once(released_id)
        .chain(staff_uploads.iter().copied())
        .chain(portal_uploads.iter().copied())
        .collect();
    for path in [
        format!("/api/v1/documents?patient_id={patient_id}"),
        format!("/api/v1/patients/{patient_id}/documents"),
    ] {
        let (status, body) = json_request(&app, "GET", &path, &assistant_bearer, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        let ids = listed_ids(&body);
        for document_id in &every_document {
            assert!(
                ids.contains(&document_id.to_string()),
                "{path}: {document_id} in {body}"
            );
        }
    }
    for document_id in staff_uploads.iter().chain(&portal_uploads) {
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}"),
            &assistant_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "detail {document_id}: {body}");
        let (status, _) = bytes_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}/download"),
            &assistant_bearer,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "download {document_id}");
    }

    // Read-only: the assistant changes, uploads and deletes nothing.
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{released_id}/update"),
        &assistant_bearer,
        Some(json!({ "art": "lab_report" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &assistant_bearer,
        &[("patient_id", patient_id.to_string())],
        &format!("assistant-{tag}.pdf"),
        "application/pdf",
        b"%PDF-assistant-upload%",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// QA 2026-10-12 B2-04: "Upload document" in the patient card honours an
/// unticked "medical document" and sends no default type; a passport scan
/// uploaded by staff is never medical — Billing opens it like the one the
/// patient uploaded — while a doctor letter stays medical whatever the form
/// sent.
#[tokio::test]
async fn staff_upload_honours_the_medical_flag_and_keeps_id_scans_non_medical() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("staff-upload-flag");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");

    let upload = |file: String, auto_name: String, is_medical: &'static str| {
        let app = app.clone();
        let admin_bearer = admin_bearer.clone();
        async move {
            let (status, body) = multipart_upload(
                &app,
                "/api/v1/documents/upload",
                &admin_bearer,
                &[
                    ("patient_id", patient_id.to_string()),
                    ("auto_name", auto_name),
                    ("status", "active".to_string()),
                    ("visibility", "internal".to_string()),
                    ("is_medical", is_medical.to_string()),
                ],
                &file,
                "application/pdf",
                b"%PDF-staff-upload%",
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{file}: {body}");
            Uuid::parse_str(body["id"].as_str().unwrap()).unwrap()
        }
    };
    let detail = |document_id: Uuid| {
        let app = app.clone();
        let admin_bearer = admin_bearer.clone();
        async move {
            let (status, body) = json_request(
                &app,
                "GET",
                &format!("/api/v1/documents/{document_id}"),
                &admin_bearer,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body
        }
    };

    // Unticked, no type: a plain scan is stored as it was sent.
    let scan = upload(
        format!("scan-{tag}.pdf"),
        format!("Scan Mia {tag}"),
        "false",
    )
    .await;
    let body = detail(scan).await;
    assert_eq!(body["is_medical"], false, "{body}");
    assert_ne!(body["art"], "report", "{body}");

    // The default tick on a passport scan: an identity document, not medical.
    let passport = upload(
        format!("reisepass-{tag}.pdf"),
        format!("Reisepass {tag}"),
        "true",
    )
    .await;
    let body = detail(passport).await;
    assert_eq!(body["is_medical"], false, "{body}");
    assert_eq!(body["category"], "identity", "{body}");
    let (status, _) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{passport}/download"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "billing opens the staff ID scan");

    // A doctor letter stays medical although the form sent "false".
    let letter = upload(
        format!("arztbrief-{tag}.pdf"),
        format!("Arztbrief {tag}"),
        "false",
    )
    .await;
    let body = detail(letter).await;
    assert_eq!(body["is_medical"], true, "{body}");
    let (status, _) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{letter}/download"),
        &billing_bearer,
    )
    .await;
    assert!(
        matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
        "billing does not open medical documents: {status}"
    );
}

/// QA 2026-10-12 B2-05: the consent forms for a child are not generated for
/// an adult patient.
#[tokio::test]
async fn child_consent_forms_are_refused_for_an_adult_patient() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("child-consent-adult");
    let adult_id = seed_patient(&pool, admin_id, &tag).await;
    for template_id in ["consent_data_release_child", "consent_data_release_single"] {
        let (status, body) = json_request(
            &app,
            "POST",
            "/api/v1/documents/generate",
            &admin_bearer,
            Some(json!({
                "template_id": template_id,
                "patient_id": adult_id,
                "language": "de",
                "bindings": {
                    "child_name": "Mia Muster",
                    "guardian_name": "Anna Muster"
                }
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{template_id}: {body}"
        );
        assert_eq!(body["error"], "child_consent_for_adult", "{body}");
    }
}

/// QA 2026-10-12 B2-07: a converted lead's signed DSGVO consent (type and
/// compliance kind `dsgvo`) fulfils the consent form, as it sets "DSGVO" in
/// the legal status; after a revocation only a consent signed later does.
#[tokio::test]
async fn a_signed_dsgvo_consent_of_any_type_fulfils_the_consent_form() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("dsgvo-consent-form");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let alerts = required_document_alerts(&app, &admin_bearer, patient_id).await;
    assert!(!rule_fulfilled(&alerts, "consent_form"), "{alerts}");

    sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, auto_name, original_filename, art, category, status, visibility,
                is_medical, mime_type, file_size, version_root_document_id, version_number,
                uploaded_by, compliance_kind, signed_at, signed_by
           ) VALUES (
                $3, $1, 'DSGVO-Einwilligung', 'dsgvo.pdf', 'dsgvo', NULL, 'active', 'internal',
                false, 'application/pdf', 1234, $3, 1,
                $2, 'dsgvo', now() - interval '2 days', $2
           )"#,
    )
    .bind(patient_id)
    .bind(admin_id)
    .bind(Uuid::new_v4())
    .execute(&pool)
    .await
    .unwrap();
    let alerts = required_document_alerts(&app, &admin_bearer, patient_id).await;
    assert!(rule_fulfilled(&alerts, "consent_form"), "{alerts}");

    // Revoked in the consent register after it was signed: no longer counted.
    sqlx::query(
        r#"UPDATE patients
           SET legal_status = COALESCE(legal_status, '{}'::jsonb)
                   || jsonb_build_object('dsgvo_signed', false,
                                         'dsgvo_revoked_at', to_jsonb(now() - interval '1 day'))
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();
    let alerts = required_document_alerts(&app, &admin_bearer, patient_id).await;
    assert!(!rule_fulfilled(&alerts, "consent_form"), "{alerts}");
}

/// QA 2026-10-12 B2-12: an upload of a lead cabinet waiting in the intake
/// queue names its lead; B-12: the legacy duplicate categories are not
/// offered for a new choice.
#[tokio::test]
async fn intake_queue_names_the_lead_and_legacy_categories_are_not_selectable() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("intake-lead-name");
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, created_by)
           VALUES ('Nora', $1, $2, $3)
           RETURNING id"#,
    )
    .bind(format!("Muster{tag}"))
    .bind(format!("{tag}@example.com"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let document_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO documents (
                id, lead_id, auto_name, original_filename, art, category, status, visibility,
                is_medical, mime_type, file_size, version_root_document_id, version_number,
                uploaded_by
           ) VALUES ($3, $1, 'befund-lead.pdf', 'befund-lead.pdf', 'patient_upload', NULL,
                     'active', 'internal', false, 'application/pdf', 1234, $3, 1, $2)
           RETURNING id"#,
    )
    .bind(lead_id)
    .bind(admin_id)
    .bind(Uuid::new_v4())
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/intake-queue",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = body
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == document_id.to_string())
        .unwrap_or_else(|| panic!("lead upload in the intake queue: {body}"));
    assert_eq!(row["lead_name"], format!("Nora Muster{tag}"), "{row}");

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/meta/categories",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let selectable = |key: &str| {
        body["categories"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["key"] == key)
            .unwrap_or_else(|| panic!("category {key} in {body}"))["selectable"]
            .clone()
    };
    for legacy in ["medical_report", "conclusion", "lab_analysis"] {
        assert_eq!(selectable(legacy), false, "{legacy}");
    }
    for kept in [
        "medical_bericht",
        "medical_befund",
        "medical_lab",
        "personal_passport",
    ] {
        assert_eq!(selectable(kept), true, "{kept}");
    }
}

#[tokio::test]
async fn document_meta_endpoints_return_seeded_categories_and_staff() {
    let Some((app, pool, admin_id, _admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-meta");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");

    sqlx::query(
        r#"INSERT INTO ref_document_categories (id, name_de, name_en, is_medical)
           VALUES ($1, $2, $3, $4)
           ON CONFLICT (id) DO UPDATE SET name_en = EXCLUDED.name_en"#,
    )
    .bind(format!("cat-{tag}"))
    .bind("Arztbrief")
    .bind("Doctor Letter")
    .bind(true)
    .execute(&pool)
    .await
    .unwrap();

    let _ = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &format!("{tag}-doc"),
    )
    .await;

    let (status, staff_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/meta/staff",
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        staff_body
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["role"] == "ceo")
    );

    let (status, categories_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/meta/categories",
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        categories_body["categories"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["label"] == "Doctor Letter")
    );
    assert!(
        categories_body["arts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item == "arztbrief")
    );
}

#[tokio::test]
async fn document_templates_can_generate_treatment_plan_pdf_document() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-template");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
           VALUES ($1, $2, 'execution', 'active', $3)
           RETURNING id"#,
    )
    .bind(format!("AUF-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE appointments SET order_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO order_planning_preparation (order_id, treatment_plan_note)
           VALUES ($1, $2)"#,
    )
    .bind(order_id)
    .bind("Patient benötigt Dolmetscherkoordination vor Aufnahme.")
    .execute(&pool)
    .await
    .unwrap();
    // The plan names the visit by the doctor's specialization and prints the
    // day's preparation note, never the doctor, the clinic or the place
    // (owner 2026-11-14).
    sqlx::query(
        r#"UPDATE appointments
           SET title = $2, time_start = '09:30', time_end = '10:30',
               category = 'consultation', location = $3,
               patient_preparation_note = 'Bitte nicht frühstücken!'
           WHERE id = $1"#,
    )
    .bind(appointment_id)
    .bind(format!("Doctor {tag}"))
    .bind(format!("Clinic Street 1, City {tag}"))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO provider_doctor_specializations (doctor_id, specialization_id, is_primary)
           SELECT $1, id, TRUE FROM medical_specializations WHERE code = 'kardiologie'
           ON CONFLICT DO NOTHING"#,
    )
    .bind(doctor_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, catalog_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/templates",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        catalog_body["templates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == "treatment_plan")
    );

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "treatment_plan",
            "patient_id": patient_id,
            "order_id": order_id,
            "appointment_id": appointment_id,
            "language": "de",
            "text_block_keys": ["fasting", "bring_documents"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let preview_html = body["preview_html"].as_str().unwrap();
    assert!(preview_html.contains("Untersuchungsplan"));
    assert!(preview_html.contains("Bitte nüchtern bleiben"));
    assert!(!preview_html.contains("Patient benötigt Dolmetscherkoordination"));
    assert!(preview_html.contains("Mi., 15.04.2026"), "{preview_html}");
    assert!(
        preview_html.contains("Bitte nicht frühstücken!"),
        "{preview_html}"
    );
    assert!(
        preview_html.contains("Beratung – Kardiologie"),
        "{preview_html}"
    );
    assert!(preview_html.contains("09:30"), "{preview_html}");
    for hidden in [
        format!("Doctor {tag}"),
        format!("Clinic {tag}"),
        format!("City {tag}"),
        "Leistungserbringer".to_string(),
        "Arzt:".to_string(),
        "Ort:".to_string(),
        "10:30".to_string(),
    ] {
        assert!(!preview_html.contains(&hidden), "{hidden}: {preview_html}");
    }

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["art"], "treatment_plan");
    assert_eq!(detail_body["mime_type"], "application/pdf");
    assert_eq!(detail_body["visibility"], "patient_visible");

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.len() > 1000);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(!pdf_text.contains("Planungsnotiz"));
    assert!(!pdf_text.contains("Patient benötigt Dolmetscherkoordination"));
    assert!(!pdf_text.contains("Leistungserbringer"), "{pdf_text}");
    assert!(!pdf_text.contains(&format!("Doctor {tag}")), "{pdf_text}");
    // The patient's plan is no working document (QA round 14).
    assert!(!pdf_text.contains("Arbeitsdokument"), "{pdf_text}");
}

#[tokio::test]
async fn ceo_can_generate_admin_document_templates_as_pdf() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("admin-docs");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let minor_id = seed_minor_patient(&pool, admin_id, &format!("{tag}-minor")).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    let _quote_id = seed_quote_for_order(&pool, order_id, admin_id, &tag).await;

    let cases: [(&str, &str, serde_json::Value); 7] = [
        (
            "single_order",
            "administrative_single_order",
            json!({
                "order_number": "EA-2026-1",
                "order_date": "2025-11-11",
                "contract_date": "2025-11-11",
                "specialties": "Gastroenterologie, Dermatologie",
                "period_from": "2025-11-17",
                "period_to": "2025-11-19",
                "payer_name": "Justus Geldgeber",
                "payer_birth_date": "2000-01-01"
            }),
        ),
        (
            "order_cost_estimate",
            "finance_order_cost_estimate",
            json!({
                "order_sequence": 1,
                "order_number": "EA-2026-1",
                "order_date": "2025-11-11",
                "contract_date": "2025-11-11",
                "quote_number": "KV-2026-1",
                "bank_iban": "DE00 0000 0000 0000 0000 00",
                "service_lines": [
                    {
                        "description": "Organisation der Behandlung",
                        "fee": "999,00 EUR",
                        "quantity": "1",
                        "line_total": "999,00 EUR"
                    }
                ]
            }),
        ),
        (
            "cost_coverage_declaration",
            "finance_cost_coverage",
            json!({
                "order_date": "2025-11-11",
                "contract_date": "2025-11-11",
                "payer_name": "Justus Geldgeber",
                "bank_iban": "DE00 0000 0000 0000 0000 00",
                "service_lines": [
                    {"description": "Organisation der Behandlung", "fee": "999,00 EUR"}
                ]
            }),
        ),
        (
            "cost_estimate",
            "finance_cost_estimate",
            json!({
                "order_date": "2025-11-11",
                "estimate_total": "200,00 - 2000,00 €",
                "service_lines": [
                    {"description": "Dermatologische Untersuchung", "line_total": "100,00 - 1000,00 €"}
                ]
            }),
        ),
        (
            "appointment_confirmation",
            "administrative_appointment_confirmation",
            json!({
                "doc_id": "1251119",
                "passport_number": "MA1234567",
                "passport_valid_until": "2050-01-01",
                "period_from": "2025-11-17",
                "clinics": [
                    {"name": "Klinik München", "address": "Musterstr. 1, München"}
                ],
                "contact_phones": "0176 9999999"
            }),
        ),
        (
            "consent_data_release_child",
            "consent",
            json!({
                "child_name": "Max Musterman",
                "child_birth_date": "2015-01-01",
                "guardian_name": "Erika Musterman",
                "guardian2_name": "Hans Musterman"
            }),
        ),
        (
            "consent_data_release_single",
            "consent",
            json!({
                "child_name": "Max Musterman",
                "child_birth_date": "2015-01-01",
                "guardian_name": "Erika Musterman"
            }),
        ),
    ];

    for (template_id, expected_category, bindings) in cases {
        let expected_bindings = bindings.clone();
        let mut payload = json!({
            "template_id": template_id,
            "patient_id": if is_child_consent_template(template_id) { minor_id } else { patient_id },
            "language": "de",
            "bindings": bindings,
        });
        if matches!(
            template_id,
            "single_order" | "order_cost_estimate" | "cost_coverage_declaration" | "cost_estimate"
        ) {
            payload["order_id"] = json!(order_id);
        }
        let (status, body) = json_request(
            &app,
            "POST",
            "/api/v1/documents/generate",
            &admin_bearer,
            Some(payload),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "generate {template_id}: {body:?}");
        assert_eq!(body["language"], "de", "{template_id}");
        assert_eq!(body["generated_template_id"], template_id, "{template_id}");
        let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

        let (status, detail_body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}"),
            &admin_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(detail_body["mime_type"], "application/pdf", "{template_id}");
        assert_eq!(detail_body["category"], expected_category, "{template_id}");
        assert_eq!(
            detail_body["generated_template_id"], template_id,
            "{template_id}"
        );
        assert_eq!(
            bindings_without_generation_metadata(&detail_body["generated_bindings"]),
            expected_bindings,
            "{template_id} must persist its exact binding snapshot"
        );
        if matches!(
            template_id,
            "single_order" | "order_cost_estimate" | "cost_coverage_declaration"
        ) {
            let fingerprint = detail_body["generated_bindings"]["_contracting_party_fingerprint"]
                .as_str()
                .expect("contractual documents record their current party fingerprint");
            assert_eq!(fingerprint.len(), 64);
            assert!(fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()));
        }
        let expected_sensitivity = if matches!(
            template_id,
            "single_order" | "order_cost_estimate" | "cost_coverage_declaration" | "cost_estimate"
        ) {
            "Financial"
        } else {
            "Patient Identity"
        };
        assert_eq!(
            detail_body["data_sensitivity"], expected_sensitivity,
            "{template_id}"
        );

        let (status, bytes) = bytes_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}/download"),
            &admin_bearer,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "download {template_id}");
        assert!(bytes.starts_with(b"%PDF-"), "{template_id} is not a PDF");
        assert!(bytes.len() > 800, "{template_id} PDF too small");
    }
}

#[tokio::test]
async fn appointment_confirmation_auto_generates_doc_id() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("appointment-doc-id");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "appointment_confirmation",
            "patient_id": patient_id,
            "language": "de",
            "bindings": {
                "period_from": "2025-11-17",
                "clinics": [
                    {"name": "Klinik München", "address": "Musterstr. 1, München"}
                ],
                "contact_phones": "0176 9999999"
            }
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "generate appointment confirmation: {body:?}"
    );
    assert_eq!(body["generated_template_id"], "appointment_confirmation");
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    // The readable sequential number every document gets (QA 2026-10-11
    // B-19), printed as the Doc.-ID and stored as the document number.
    let expected_doc_id = body["document_number"].as_str().unwrap().to_string();
    assert!(
        is_sequential_document_number(&expected_doc_id, "DOC"),
        "{expected_doc_id}"
    );
    assert_eq!(detail_number(&pool, document_id).await, expected_doc_id);

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF-"));

    let pdf_text = extract_pdf_text(&bytes);
    assert!(
        pdf_text.contains(&expected_doc_id),
        "generated appointment confirmation must include auto Doc.-ID {expected_doc_id}; got: {pdf_text:?}"
    );
    assert!(
        pdf_text.contains("Reisepass Nr.: ____________"),
        "generated appointment confirmation must keep the passport-number socket when no binding is provided; got: {pdf_text:?}"
    );
    assert!(
        pdf_text.contains("gültig bis ____________"),
        "generated appointment confirmation must keep the passport-validity socket when no binding is provided; got: {pdf_text:?}"
    );
    assert!(
        !pdf_text.contains("Doc.-ID: ____________"),
        "generated appointment confirmation must not leave Doc.-ID blank; got: {pdf_text:?}"
    );

    let (status, extraction_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/text-extraction"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(extraction_body["status"], "completed");
    assert_eq!(extraction_body["method"], "pdf_text");
    assert!(
        extraction_body["extracted_text"]
            .as_str()
            .unwrap_or_default()
            .contains(&expected_doc_id),
        "generated PDFs should persist extracted text for edit prefill"
    );
}

/// Owner 2026-11-30: a generated patient document nobody signs (the
/// Terminbestätigung) starts active and is released to the portal at once; a
/// real draft is still refused, and a document to sign still starts a draft.
#[tokio::test]
async fn unsigned_generated_document_starts_active_and_is_released_at_once() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("unsigned-doc-active");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let portal_user = seed_user(&pool, &format!("{tag}-portal"), "patient").await;
    seed_patient_assignment(&pool, patient_id, portal_user, admin_id).await;
    let confirmation = |status: Option<&str>| {
        let mut body = json!({
            "template_id": "appointment_confirmation",
            "patient_id": patient_id,
            "language": "de",
            "bindings": {
                "period_from": "2025-11-17",
                "clinics": [{ "name": "Klinik München", "address": "Musterstr. 1, München" }]
            }
        });
        if let Some(status) = status {
            body["status"] = json!(status);
        }
        body
    };

    let (status, catalog) = json_request(
        &app,
        "GET",
        "/api/v1/documents/templates",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let default_status = |id: &str| {
        catalog["templates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id)
            .map(|item| item["default_status"].clone())
    };
    assert_eq!(
        default_status("appointment_confirmation"),
        Some(json!("active"))
    );
    assert_eq!(default_status("framework_contract"), Some(json!("draft")));
    assert_eq!(
        default_status("confidentiality_release"),
        Some(json!("draft"))
    );

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(confirmation(None)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let document_id = body["id"].as_str().unwrap().to_string();
    let stored: String = sqlx::query_scalar("SELECT status FROM documents WHERE id = $1::uuid")
        .bind(&document_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, "active");
    // Active is not released: the patient sees it only after the release.
    let patient_bearer = auth_header_for(portal_user, "patient");
    let portal_ids = || async {
        let (status, body) =
            json_request(&app, "GET", "/api/v1/me/documents", &patient_bearer, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body.as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["id"].as_str().map(str::to_string))
            .collect::<Vec<_>>()
    };
    assert!(!portal_ids().await.contains(&document_id));
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/portal-release"),
        &admin_bearer,
        Some(json!({ "requires_confirmation": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(portal_ids().await.contains(&document_id));

    // A draft staff ask for stays unreleasable.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(confirmation(Some("draft"))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let draft_id = body["id"].as_str().unwrap().to_string();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{draft_id}/portal-release"),
        &admin_bearer,
        Some(json!({ "requires_confirmation": false })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // The Schweigepflichtsentbindung is signed: a draft until then.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "confidentiality_release",
            "patient_id": patient_id,
            "language": "de",
            "bindings": { "party_sign_place": "Berlin" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let signed_id = body["id"].as_str().unwrap().to_string();
    let stored: String = sqlx::query_scalar("SELECT status FROM documents WHERE id = $1::uuid")
        .bind(&signed_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, "draft");
}

#[tokio::test]
async fn appointment_confirmation_extracts_passport_bindings_for_edit_prefill() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("appointment-passport-prefill");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "appointment_confirmation",
            "patient_id": patient_id,
            "language": "de",
            "bindings": {
                "passport_number": "MA1234567",
                "passport_valid_until": "2050-01-01",
                "period_from": "2025-11-17",
                "clinics": [
                    {"name": "Klinik München", "address": "Musterstr. 1, München"}
                ],
                "contact_phones": "0176 9999999"
            }
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "generate appointment confirmation with passport: {body:?}"
    );
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, extraction_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/text-extraction"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(extraction_body["status"], "completed");
    assert_eq!(extraction_body["method"], "pdf_text");
    let extracted_text = extraction_body["extracted_text"]
        .as_str()
        .unwrap_or_default();
    assert!(
        extracted_text.contains("MA1234567"),
        "passport number must be available for edit prefill; got: {extracted_text:?}"
    );
    assert!(
        extracted_text.contains("01.01.2050"),
        "passport validity must be available for edit prefill; got: {extracted_text:?}"
    );
}

#[tokio::test]
async fn consent_child_autofills_guardians_from_patient_relations() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("consent-guardian-autofill");
    let child_id = seed_minor_patient(&pool, admin_id, &tag).await;

    // The child has two unlinked guardians recorded as relations. Their roles must
    // remain neutral because no related patient gender is available.
    // Short single-token names so they don't wrap in the generated PDF.
    let guardian_one = "Erikaautofillmother";
    let guardian_two = "Hansautofillfather";
    sqlx::query(
        r#"INSERT INTO patient_relations (patient_id, related_name, relation_type, created_at)
           VALUES ($1, $2, 'parent', now() - interval '1 minute'),
                  ($1, $3, 'guardian', now())"#,
    )
    .bind(child_id)
    .bind(guardian_one)
    .bind(guardian_two)
    .execute(&pool)
    .await
    .unwrap();

    // Generate WITHOUT manual guardian bindings — they must be auto-filled from relations.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "consent_data_release_child",
            "patient_id": child_id,
            "language": "de",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "generate consent: {body:?}");
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(
        pdf_text.contains(guardian_one),
        "first guardian must be auto-filled from relations; got: {pdf_text:?}"
    );
    assert!(
        pdf_text.contains("Personensorgeberechtigte/r 1"),
        "{pdf_text:?}"
    );
    assert!(
        pdf_text.contains("Personensorgeberechtigte/r 2"),
        "{pdf_text:?}"
    );
    assert!(
        pdf_text.contains(guardian_two),
        "second guardian must be auto-filled from relations; got: {pdf_text:?}"
    );
}

#[tokio::test]
async fn consent_child_keeps_linked_parent_people_without_relationship_labels() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("consent-guardian-gender");
    let child_id = seed_minor_patient(&pool, admin_id, &format!("{tag}-child")).await;
    let father_id = seed_patient(&pool, admin_id, &format!("{tag}-father")).await;
    let mother_id = seed_patient(&pool, admin_id, &format!("{tag}-mother")).await;
    sqlx::query("UPDATE patients SET gender = 'male' WHERE id = $1")
        .bind(father_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE patients SET gender = 'female' WHERE id = $1")
        .bind(mother_id)
        .execute(&pool)
        .await
        .unwrap();

    let father_name = "Fathergenderbinding";
    let mother_name = "Mothergenderbinding";
    sqlx::query(
        r#"INSERT INTO patient_relations (
                patient_id, related_patient_id, related_name, relation_type, created_at
           ) VALUES
                ($1, $2, $3, 'parent', now() - interval '1 minute'),
                ($1, $4, $5, 'parent', now())"#,
    )
    .bind(child_id)
    .bind(father_id)
    .bind(father_name)
    .bind(mother_id)
    .bind(mother_name)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "consent_data_release_child",
            "patient_id": child_id,
            "language": "de",
            "bindings": {
                "guardian_label": "Vater",
                "guardian2_label": "Hut"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "generate consent: {body:?}");
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["generated_bindings"]["guardian_label"], "Vater");
    assert_eq!(detail["generated_bindings"]["guardian2_label"], "Hut");
    let document_number = detail["document_number"].as_str().unwrap().to_string();

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(
        pdf_text.contains(&format!("Dokument-Nr.: {document_number}")),
        "{pdf_text:?}"
    );
    assert!(pdf_text.contains("Seite: 1/"), "{pdf_text:?}");
    assert!(
        !pdf_text.to_ascii_lowercase().contains("c/o"),
        "{pdf_text:?}"
    );
    // The parents are the contracting representatives (2026-10-19): linked to
    // their own patient records, they are printed with those records' names.
    assert!(
        pdf_text.contains("-father, geb. am 01.01.1990"),
        "{pdf_text:?}"
    );
    assert!(
        pdf_text.contains("-mother, geb. am 01.01.1990"),
        "{pdf_text:?}"
    );
    let _ = (father_name, mother_name);
    assert!(!pdf_text.contains("Vater"), "{pdf_text:?}");
    assert!(!pdf_text.contains("Hut"), "{pdf_text:?}");
}

#[tokio::test]
async fn ceo_can_generate_every_builtin_document_template_as_pdf() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("all-doc-templates");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    // Patient stickers render "ID: <patient_id>" as a single line; the default ~40-char
    // test id wraps to "ID:\n<id>" and only breaks the PDF text assertion (not generation).
    // Keep this all-template smoke fixture printable on the smallest label.
    // Long names and overflow rejection have their own physical-format tests.
    sqlx::query(
        "UPDATE patients SET patient_id = $2,first_name='Anna',last_name='Testova' WHERE id = $1",
    )
    .bind(patient_id)
    .bind(format!("PT-{}", &tag[tag.len().saturating_sub(6)..]))
    .execute(&pool)
    .await
    .unwrap();
    configure_patient_label_profile(&pool, patient_id).await;

    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    let _quote_id = seed_quote_for_order(&pool, order_id, admin_id, &tag).await;
    let medication_provider_id = seed_provider(&pool, &format!("{tag}-medication")).await;
    let medication_doctor_id =
        seed_doctor(&pool, medication_provider_id, &format!("{tag}-medication")).await;
    seed_patient_medication(
        &pool,
        patient_id,
        Some(medication_doctor_id),
        "Bisoprolol 2.5",
        "Bisoprolol",
        "2.5",
        "1",
        "mg",
        "dauer",
        "aktiv",
        "Template coverage",
        None,
    )
    .await;

    let expected_template_ids = [
        "free_text_document",
        "treatment_plan",
        "medication_summary",
        "framework_contract",
        "visa_invitation_letter",
        "patient_sticker_compact",
        "patient_sticker_standard",
        "patient_sticker_sheet",
        "single_order",
        "order_cost_estimate",
        "cost_coverage_declaration",
        "cost_estimate",
        "appointment_confirmation",
        "consent_data_release_child",
        "consent_data_release_single",
    ];

    let (status, catalog_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/templates",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let catalog_templates = catalog_body["templates"].as_array().unwrap();
    for template_id in expected_template_ids {
        assert!(
            catalog_templates
                .iter()
                .any(|item| item["id"] == template_id),
            "template catalog is missing {template_id}"
        );
    }

    struct TemplateCase {
        template_id: &'static str,
        expected_art: &'static str,
        expected_category: &'static str,
        order_id: Option<Uuid>,
        appointment_id: Option<Uuid>,
        bindings: Value,
        text_block_keys: Vec<&'static str>,
        min_pdf_size: usize,
        expected_pdf_text: &'static str,
    }

    let cases = vec![
        TemplateCase {
            template_id: "free_text_document",
            expected_art: "free_text_document",
            expected_category: "administrative",
            order_id: None,
            appointment_id: None,
            bindings: json!({}),
            text_block_keys: vec![],
            min_pdf_size: 800,
            expected_pdf_text: "Individueller Freitext",
        },
        TemplateCase {
            template_id: "treatment_plan",
            expected_art: "treatment_plan",
            expected_category: "treatment_plan",
            order_id: None,
            appointment_id: Some(appointment_id),
            bindings: json!({}),
            text_block_keys: vec!["fasting"],
            min_pdf_size: 1000,
            expected_pdf_text: "Untersuchungsplan",
        },
        TemplateCase {
            template_id: "medication_summary",
            expected_art: "medication_summary",
            expected_category: "medication_summary",
            order_id: None,
            appointment_id: None,
            bindings: json!({}),
            text_block_keys: vec!["doctor_changes_only"],
            min_pdf_size: 1000,
            expected_pdf_text: "Medikamentenübersicht",
        },
        TemplateCase {
            template_id: "framework_contract",
            expected_art: "framework_contract",
            expected_category: "contract",
            order_id: Some(order_id),
            appointment_id: None,
            bindings: json!({}),
            text_block_keys: vec!["contract_scope_clause"],
            min_pdf_size: 1000,
            expected_pdf_text: "RAHMENDIENSTLEISTUNGSVERTRAG",
        },
        TemplateCase {
            template_id: "visa_invitation_letter",
            expected_art: "visa_invitation",
            expected_category: "visa_invitation_letter",
            order_id: Some(order_id),
            appointment_id: Some(appointment_id),
            bindings: json!({}),
            text_block_keys: vec![],
            min_pdf_size: 1000,
            expected_pdf_text: "Einladungsschreiben",
        },
        TemplateCase {
            template_id: "patient_sticker_compact",
            expected_art: "patient_sticker",
            expected_category: "administrative",
            order_id: None,
            appointment_id: None,
            bindings: json!({}),
            text_block_keys: vec![],
            min_pdf_size: 500,
            expected_pdf_text: "ID: PT-",
        },
        TemplateCase {
            template_id: "patient_sticker_standard",
            expected_art: "patient_sticker",
            expected_category: "administrative",
            order_id: None,
            appointment_id: None,
            bindings: json!({}),
            text_block_keys: vec![],
            min_pdf_size: 500,
            expected_pdf_text: "ID: PT-",
        },
        TemplateCase {
            template_id: "patient_sticker_sheet",
            expected_art: "patient_sticker",
            expected_category: "administrative",
            order_id: None,
            appointment_id: None,
            bindings: json!({}),
            text_block_keys: vec![],
            min_pdf_size: 500,
            expected_pdf_text: "ID: PT-",
        },
        TemplateCase {
            template_id: "single_order",
            expected_art: "single_order",
            expected_category: "administrative_single_order",
            order_id: Some(order_id),
            appointment_id: None,
            bindings: json!({
                "order_sequence": 2,
                "order_number": "EA-ALL-1",
                "order_date": "2026-05-01",
                "contract_date": "2026-04-01",
                "specialties": "Kardiologie",
                "examination_purpose": "kardiologischen Abklärung",
                "treatment_purpose": "eine interventionelle Behandlung",
                "period_from": "2026-06-01",
                "period_to": "2026-06-05",
                "payer_salutation": "Frau",
                "payer_name": "Template Payer",
                "payer_birth_date": "1980-01-01",
                "order_components": "Anlage A: Vorbefunde und Medikationsliste"
            }),
            text_block_keys: vec![],
            min_pdf_size: 800,
            expected_pdf_text: "Anlage A: Vorbefunde",
        },
        TemplateCase {
            template_id: "order_cost_estimate",
            expected_art: "order_cost_estimate",
            expected_category: "finance_order_cost_estimate",
            order_id: Some(order_id),
            appointment_id: None,
            bindings: json!({
                "order_date": "2026-05-01",
                "contract_date": "2026-04-01"
            }),
            text_block_keys: vec![],
            min_pdf_size: 800,
            expected_pdf_text: "Koordination vor stationärer Aufnahme",
        },
        TemplateCase {
            template_id: "cost_coverage_declaration",
            expected_art: "cost_coverage_declaration",
            expected_category: "finance_cost_coverage",
            order_id: Some(order_id),
            appointment_id: None,
            bindings: json!({
                "order_date": "2026-05-01",
                "contract_date": "2026-04-01",
                "payer_name": "Template Payer",
                "bank_iban": "DE00 0000 0000 0000 0000 00",
                "service_lines": [
                    {"description": "Organisation der Behandlung", "fee": "999,00 EUR"}
                ]
            }),
            text_block_keys: vec![],
            min_pdf_size: 800,
            expected_pdf_text: "Template Payer",
        },
        TemplateCase {
            template_id: "cost_estimate",
            expected_art: "cost_estimate",
            expected_category: "finance_cost_estimate",
            order_id: Some(order_id),
            appointment_id: None,
            // The VKS lists medical services only, never the order's agency lines.
            bindings: json!({
                "order_date": "2026-05-01",
                "service_lines": [
                    {"description": "Kardiologische Untersuchung", "line_total": "1.000,00 - 1.500,00 EUR"}
                ],
                "estimate_total": "1.000,00 - 1.500,00 EUR"
            }),
            text_block_keys: vec![],
            min_pdf_size: 800,
            expected_pdf_text: "Kardiologische Untersuchung",
        },
        TemplateCase {
            template_id: "appointment_confirmation",
            expected_art: "appointment_confirmation",
            expected_category: "administrative_appointment_confirmation",
            order_id: Some(order_id),
            appointment_id: Some(appointment_id),
            bindings: json!({
                "doc_id": "ALL-1251119",
                "passport_number": "MA1234567",
                "passport_valid_until": "2050-01-01",
                "period_from": "2026-06-01",
                "clinics": [
                    {"name": "Klinik München", "address": "Musterstr. 1, München"}
                ],
                "contact_phones": "0176 9999999"
            }),
            text_block_keys: vec![],
            min_pdf_size: 800,
            expected_pdf_text: "ALL-1251119",
        },
        TemplateCase {
            template_id: "consent_data_release_child",
            expected_art: "consent_data_release",
            expected_category: "consent",
            order_id: None,
            appointment_id: None,
            bindings: json!({
                "child_name": "Max Mustermann",
                "child_birth_date": "2015-01-01",
                "guardian_name": "Erika Mustermann",
                "guardian2_name": "Hans Mustermann"
            }),
            text_block_keys: vec![],
            min_pdf_size: 800,
            expected_pdf_text: "Max Mustermann",
        },
        TemplateCase {
            template_id: "consent_data_release_single",
            expected_art: "consent_data_release",
            expected_category: "consent",
            order_id: None,
            appointment_id: None,
            bindings: json!({
                "child_name": "Max Mustermann",
                "child_birth_date": "2015-01-01",
                "guardian_name": "Erika Mustermann"
            }),
            text_block_keys: vec![],
            min_pdf_size: 800,
            expected_pdf_text: "Max Mustermann",
        },
    ];

    assert_eq!(cases.len(), expected_template_ids.len());

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "free_text_document",
            "patient_id": patient_id,
            "language": "de",
            "manual_text": "   "
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "Free text document requires document text");

    let minor_id = seed_minor_patient(&pool, admin_id, &format!("{tag}-minor")).await;
    for case in cases {
        let mut payload = json!({
            "template_id": case.template_id,
            "patient_id": if is_child_consent_template(case.template_id) { minor_id } else { patient_id },
            "language": "de",
            "bindings": case.bindings,
            "text_block_keys": case.text_block_keys,
        });
        if case.template_id == "free_text_document" {
            payload["introduction"] = json!(format!("Intro for {}", case.template_id));
            payload["closing_note"] = json!(format!("Closing for {}", case.template_id));
        }
        if case.template_id == "free_text_document" {
            payload["title_override"] = json!("Individuelles Dokument");
            payload["manual_text"] = json!("Individueller Freitext für den Patienten.");
        }
        if let Some(order_id) = case.order_id {
            payload["order_id"] = json!(order_id);
        }
        if let Some(appointment_id) = case.appointment_id {
            payload["appointment_id"] = json!(appointment_id);
        }

        let (status, body) = json_request(
            &app,
            "POST",
            "/api/v1/documents/generate",
            &admin_bearer,
            Some(payload),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "generate {}: {body:?}",
            case.template_id
        );
        assert_eq!(body["language"], "de", "{}", case.template_id);
        assert_eq!(
            body["generated_template_id"], case.template_id,
            "{}",
            case.template_id
        );

        let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
        let preview_html = body["preview_html"].as_str().unwrap();
        assert!(
            !preview_html.trim().is_empty(),
            "{} preview should not be empty",
            case.template_id
        );

        let (status, detail_body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}"),
            &admin_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "detail {}", case.template_id);
        assert_eq!(
            detail_body["art"], case.expected_art,
            "{}",
            case.template_id
        );
        assert_eq!(
            detail_body["category"], case.expected_category,
            "{}",
            case.template_id
        );
        assert_eq!(
            detail_body["generated_template_id"], case.template_id,
            "{}",
            case.template_id
        );
        assert_eq!(
            detail_body["mime_type"], "application/pdf",
            "{}",
            case.template_id
        );
        // Owner 2026-11-30: a patient document with signature frames is a
        // draft until signed; one nobody signs is active at once.
        if detail_body["visibility"] == "patient_visible" {
            let signed: bool = sqlx::query_scalar(
                "SELECT COALESCE(generated_bindings ? '_signature_anchors', false) FROM documents WHERE id = $1",
            )
            .bind(document_id)
            .fetch_one(&pool)
            .await
            .unwrap();
            let signed_template = matches!(
                case.template_id,
                "framework_contract"
                    | "single_order"
                    | "order_cost_estimate"
                    | "consent_data_release_child"
                    | "consent_data_release_single"
            );
            assert_eq!(signed, signed_template, "{}", case.template_id);
            assert_eq!(
                detail_body["status"],
                if signed { "draft" } else { "active" },
                "{} (signature frames: {signed})",
                case.template_id
            );
        }

        let (status, bytes) = bytes_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}/download"),
            &admin_bearer,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "download {}", case.template_id);
        assert!(
            bytes.starts_with(b"%PDF-"),
            "{} is not a PDF",
            case.template_id
        );
        assert!(
            bytes.len() > case.min_pdf_size,
            "{} PDF too small: {}",
            case.template_id,
            bytes.len()
        );
        let pdf_text = extract_pdf_text(&bytes);
        assert!(
            pdf_text.contains(case.expected_pdf_text),
            "{} PDF text did not contain expected text {:?}. Extracted text: {:?}",
            case.template_id,
            case.expected_pdf_text,
            pdf_text
        );
    }
}

#[tokio::test]
async fn framework_contract_document_requires_existing_contract() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-framework-contract-missing");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "framework_contract",
            "patient_id": patient_id,
            "language": "de"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["message"],
        "Framework contract template requires an existing framework contract in scope"
    );
}

#[tokio::test]
async fn cost_coverage_declaration_includes_contract_obligations_and_annexes() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-cost-coverage-obligations");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    let _quote_id = seed_quote_for_order(&pool, order_id, admin_id, &tag).await;

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "cost_coverage_declaration",
            "patient_id": patient_id,
            "order_id": order_id,
            "language": "de",
            "bindings": {
                "order_sequence": 3,
                "order_date": "2025-11-11",
                "contract_date": "2025-11-11",
                "quote_number": "KV77777777",
                "payer_salutation": "Herr",
                "payer_name": "Justus Geldgeber",
                "payer_birth_date": "2000-01-01",
                "bank_iban": "DE00 0000 0000 0000 0000 00"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "generate cost coverage: {body:?}");
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF-"));
    let pdf_text = extract_pdf_text(&bytes);
    // Schuldbeitritt (owner decision 2026-10-03): the patient stays liable.
    assert!(pdf_text.contains("Schuldbeitritt und gesamtschuldnerische Haftung"));
    assert!(pdf_text.contains("Keine Bürgschaft"));
    assert!(!pdf_text.contains("Übernahme der Vertragspflichten"));
    assert!(pdf_text.contains("Information nach Art. 14 DSGVO"));
    assert!(pdf_text.contains("Herr Justus Geldgeber"));
    assert!(pdf_text.contains("Bestandteile der Kostenübernahmeerklärung"));
    assert!(pdf_text.contains("3. Einzelauftrag"));
    assert!(pdf_text.contains("Anlage 1"));
    assert!(
        pdf_text.contains(&format!("KV-{tag}")),
        "stored order quote must remain the source of truth: {pdf_text:?}"
    );
}

#[tokio::test]
async fn single_order_and_order_cost_estimate_are_generated_as_separate_documents() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-single-order-annex");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    let _quote_id = seed_quote_for_order(&pool, order_id, admin_id, &tag).await;
    // Owner decision 2026-10-11: the estimate names the prepayment set on the
    // order as due before the start; the rest follows with the final invoice.
    sqlx::query(
        "UPDATE orders SET prepayment_required = true, prepayment_amount = 300,
                total_estimated = 892.50 WHERE id = $1",
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();

    let bindings = json!({
        "party_sign_place": "Paris-signature",
        "party_sign_date": "2026-04-03",
        "agency_sign_place": "Munich-signature",
        "agency_sign_date": "2026-04-02",
        "bank_holder": "Configured account holder",
        "bank_iban": "DE00 0000 0000 0000 0000 00"
    });
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "single_order",
            "patient_id": patient_id,
            "order_id": order_id,
            "language": "de",
            "bindings": bindings.clone()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "generate single order: {body:?}");
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        bindings_without_generation_metadata(&detail["generated_bindings"]),
        bindings
    );
    assert!(
        detail["generated_bindings"]["_signature_anchors"].is_array(),
        "signed documents reserve Skribble signature frames: {detail}"
    );

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(
        pdf_text.contains("Anlage 1 zum 1. Einzelauftrag"),
        "{pdf_text:?}"
    );
    assert!(pdf_text.contains(&format!("KV-{tag}")), "{pdf_text:?}");
    assert!(pdf_text.contains("separates Dokument"), "{pdf_text:?}");
    assert!(pdf_text.contains("Koordination vor stationärer Aufnahme"));
    // A free quote line's note stays internal (QA T1-07).
    assert!(!pdf_text.contains("Vorprüfung"), "{pdf_text:?}");
    assert!(pdf_text.contains("HONORAR*"));
    assert!(!pdf_text.contains("Leistung — Einzelpreis — Menge — Summe"));
    assert!(!pdf_text.contains(
        "Der angegebene Gesamtbetrag ist vor Behandlungs-/Auftragsbeginn zu überweisen an"
    ));
    assert!(pdf_text.contains("Paris-signature"), "{pdf_text:?}");
    assert!(pdf_text.contains("Munich-signature"), "{pdf_text:?}");

    let (status, estimate_body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "order_cost_estimate",
            "patient_id": patient_id,
            "order_id": order_id,
            "language": "de",
            "bindings": bindings
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "generate order cost estimate: {estimate_body:?}"
    );
    let estimate_document_id = Uuid::parse_str(estimate_body["id"].as_str().unwrap()).unwrap();
    let (status, estimate_bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{estimate_document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let estimate_text = extract_pdf_text(&estimate_bytes);
    assert!(
        estimate_text.contains("Anlage 1 zum Einzelauftrag")
            && estimate_text.contains("ZUM 1. EINZELAUFTRAG"),
        "{estimate_text:?}"
    );
    assert!(
        estimate_text.contains(&format!("KV-{tag}")),
        "{estimate_text:?}"
    );
    assert!(
        estimate_text.contains("Koordination vor stationärer Aufnahme"),
        "{estimate_text:?}"
    );
    assert!(
        estimate_text.contains("Configured account holder"),
        "{estimate_text:?}"
    );
    assert!(
        estimate_text.contains("Vor Behandlungs-/Auftragsbeginn ist die vereinbarte Vorauszahlung"),
        "{estimate_text:?}"
    );
    assert!(estimate_text.contains("300,00"), "{estimate_text:?}");
    assert!(
        estimate_text
            .contains("Der verbleibende Betrag wird mit der Endabrechnung in Rechnung gestellt."),
        "{estimate_text:?}"
    );
    assert!(
        !estimate_text.contains("Der angegebene Gesamtbetrag ist vor Behandlungs-/Auftragsbeginn")
    );
    assert!(estimate_text.contains("Ggf. fordern wir während der Durchführung des Auftrages"));
    assert!(estimate_text.contains(
        "Die in der Endabrechnung angegebenen, angefallenen Kosten für von uns erbrachte Leistungen und Auslagen sind nach Zugang der Rechnung binnen 14 Tagen"
    ));
    assert!(
        estimate_text.contains("Paris-signature"),
        "{estimate_text:?}"
    );
    assert!(
        estimate_text.contains("Munich-signature"),
        "{estimate_text:?}"
    );
}

/// QA T1-07 (owner 2026-12-09): the «Заметки» of an order service stay
/// internal. The Einzelauftrag prints a catalogue line's description as its
/// scope and a free line's name, never the staff notes the quote carries.
#[tokio::test]
async fn single_order_prints_no_staff_notes_of_the_order_services() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-single-order-notes");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    // The order line takes the catalogue description as its snapshot.
    let agency_service_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO agency_service_catalog (
                service_key, service_name, description, unit_label,
                unit_price, currency, vat_rate, is_active, valid_from, created_by
           ) VALUES ($1, 'Organisation der Behandlung', 'Terminkoordination mit Katalogumfang',
                     'unit', 550, 'EUR', 19, true, '2026-01-01', $2)
           RETURNING id"#,
    )
    .bind(format!("notes_scope_{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let catalog_line: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, description, quantity, unit_price, vat_rate,
                status, agency_service_id, notes
           ) VALUES (
                $1, $2, 'Organisation der Behandlung', 1, 550, 19, 'planned', $3,
                'Kassennotiz nur intern'
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(agency_service_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let free_line: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, description, quantity, unit_price, vat_rate,
                status, notes
           ) VALUES ($1, $2, 'Aktenkopie', 1, 40, 19, 'planned', 'Freinotiz nur intern')
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    // The quote lines as the quote builder stores them: catalogue description
    // and staff notes in one `notes` text.
    sqlx::query(
        r#"INSERT INTO quotes (
                order_id, quote_number, total_net, total_vat, total_gross,
                status, valid_until, line_items, created_by
           ) VALUES ($1, $2, 590, 112.10, 702.10, 'sent', '2026-05-20', $3::jsonb, $4)"#,
    )
    .bind(order_id)
    .bind(format!("KV-{tag}"))
    .bind(json!([
        {
            "description": "Organisation der Behandlung",
            "quantity": "1",
            "unit_price": "550",
            "vat_rate": "19",
            "line_net": "550",
            "line_gross": "654.50",
            "source_order_leistung_id": catalog_line,
            "notes": "Terminkoordination mit Katalogumfang\nKassennotiz nur intern"
        },
        {
            "description": "Aktenkopie",
            "quantity": "1",
            "unit_price": "40",
            "vat_rate": "19",
            "line_net": "40",
            "line_gross": "47.60",
            "source_order_leistung_id": free_line,
            "notes": "Freinotiz nur intern"
        }
    ]))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "single_order",
            "patient_id": patient_id,
            "order_id": order_id,
            "language": "de",
            "bindings": {
                "bank_holder": "Configured account holder",
                "bank_iban": "DE00 0000 0000 0000 0000 00"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "generate single order: {body:?}");
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(pdf_text.contains("Katalogumfang"), "{pdf_text:?}");
    assert!(pdf_text.contains("Aktenkopie"), "{pdf_text:?}");
    for internal in ["Kassennotiz", "Freinotiz"] {
        assert!(!pdf_text.contains(internal), "{internal}: {pdf_text:?}");
    }
}

/// A non-cancelled invoice of the order addressed to a free-text payer with
/// `role` (`cost_bearer` or `invoice_address`).
async fn seed_invoice_with_payer(
    pool: &PgPool,
    order_id: Uuid,
    patient_id: Uuid,
    created_by: Uuid,
    tag: &str,
    role: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status,
               total_net, total_vat, total_gross, line_items, created_by,
               payer_contact_name, payer_address_street, payer_address_zip,
               payer_address_city, payer_address_country, payer_role
           ) VALUES ($1, $2, $3, 'advance', 'draft', 100, 19, 119, '[]', $4,
                     'Viktor Zahler', 'Ringstr. 9', '1010', 'Wien', 'AT', $5)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-{tag}-{role}"))
    .bind(created_by)
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn single_order_names_no_cost_bearer_for_an_invoice_to_the_partys_other_address() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-single-order-invoice-address");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    let _quote_id = seed_quote_for_order(&pool, order_id, admin_id, &tag).await;
    let generate = |app: axum::Router, bearer: String| async move {
        let (status, body) = json_request(
            &app,
            "POST",
            "/api/v1/documents/generate",
            &bearer,
            Some(json!({
                "template_id": "single_order",
                "patient_id": patient_id,
                "order_id": order_id,
                "language": "de",
                "bindings": { "party_sign_place": "Berlin", "party_sign_date": "2026-10-06" }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "generate single order: {body:?}");
        let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
        let (status, bytes) = bytes_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}/download"),
            &bearer,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        extract_pdf_text(&bytes)
    };

    // The order's only invoice goes to the party at another address (the
    // lead's "invoice to another address"): nobody joins the debt.
    let invoice_address = seed_invoice_with_payer(
        &pool,
        order_id,
        patient_id,
        admin_id,
        &tag,
        "invoice_address",
    )
    .await;
    let text = generate(app.clone(), admin_bearer.clone()).await;
    assert!(!text.contains("Kostenübernehmer"), "{text:?}");
    assert!(!text.contains("Viktor Zahler"), "{text:?}");

    // An invoice to a Kostenübernehmer of the same order names him as before.
    sqlx::query("UPDATE invoices SET status = 'cancelled' WHERE id = $1")
        .bind(invoice_address)
        .execute(&pool)
        .await
        .unwrap();
    seed_invoice_with_payer(&pool, order_id, patient_id, admin_id, &tag, "cost_bearer").await;
    let text = generate(app, admin_bearer).await;
    assert!(text.contains("Kostenübernehmer"), "{text:?}");
    assert!(text.contains("Viktor Zahler"), "{text:?}");
    assert!(text.contains("Schuldbeitritt"), "{text:?}");
}

/// A lead with its own login-less cabinet answers: who pays, and how
/// (section 8 of the form), as the cabinet stores them.
async fn seed_lead_with_payment_route(
    pool: &PgPool,
    tag: &str,
    payer_kind: &str,
    payment_method: &str,
) -> Uuid {
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, date_of_birth, legal_sex,
                              street_address, city, zip_code, country, citizenships,
                              qualification_status, compliance_status, intake_source)
           VALUES ('Anna', 'Muster', $1, DATE '1985-02-03', 'female', 'Musterweg 1', 'Berlin',
                   '10115', 'DE', '{DE}', 'qualified', 'signed', 'staff_wizard')
           RETURNING id"#,
    )
    .bind(format!("anna-{tag}@example.com"))
    .fetch_one(pool)
    .await
    .unwrap();
    let third_party = payer_kind == "third_party";
    sqlx::query(
        r#"INSERT INTO lead_payer_declarations (
               lead_id, payer_kind, payer_type, first_name, last_name, date_of_birth,
               street, zip, city, country, citizenships, relationship_kind, email,
               source_of_funds, payer_informed_at, acts_on_own_account, own_account_answered,
               payment_method, account_country, account_holder, bank_name, via_third_party)
           VALUES ($1, $2,
                   CASE WHEN $3 THEN 'person' END, CASE WHEN $3 THEN 'Viktor' END,
                   CASE WHEN $3 THEN 'Zahler' END, CASE WHEN $3 THEN DATE '1970-05-01' END,
                   CASE WHEN $3 THEN 'Ringstr. 9' END, CASE WHEN $3 THEN '1010' END,
                   CASE WHEN $3 THEN 'Wien' END, CASE WHEN $3 THEN 'AT' END,
                   CASE WHEN $3 THEN '{AT}'::text[] ELSE '{}'::text[] END,
                   CASE WHEN $3 THEN 'relative' END,
                   CASE WHEN $3 THEN 'viktor.zahler@example.com' END,
                   'employment', CASE WHEN $3 THEN now() END, true, true,
                   $4, CASE WHEN $4 IN ('bank_transfer', 'card') THEN 'DE' END,
                   CASE WHEN $4 IN ('bank_transfer', 'card') THEN 'Anna Muster' END,
                   CASE WHEN $4 = 'bank_transfer' THEN 'Musterbank' END, false)"#,
    )
    .bind(lead_id)
    .bind(payer_kind)
    .bind(third_party)
    .bind(payment_method)
    .execute(pool)
    .await
    .unwrap();
    lead_id
}

#[tokio::test]
async fn gwg_identification_sheet_prints_the_payment_route_on_the_payers_sheet() {
    let Some((app, pool, _admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let sheet_text = |app: axum::Router, bearer: String, lead_id: Uuid, subject: Option<&str>| {
        let subject = subject.map(str::to_string);
        async move {
            let mut body = json!({
                "template_id": "gwg_identification",
                "lead_id": lead_id,
                "language": "de",
                "status": "active"
            });
            if let Some(subject) = subject {
                body["bindings"] = json!({ "gwg_identification": { "subject": subject } });
            }
            let (status, generated) = json_request(
                &app,
                "POST",
                "/api/v1/documents/generate",
                &bearer,
                Some(body),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{generated}");
            let document_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();
            let (status, bytes) = bytes_request(
                &app,
                "GET",
                &format!("/api/v1/documents/{document_id}/download"),
                &bearer,
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            extract_pdf_text(&bytes)
        }
    };

    // The patient pays herself by bank transfer: her sheet carries the route.
    let own = seed_lead_with_payment_route(
        &pool,
        &unique_tag("gwg-route-self"),
        "self",
        "bank_transfer",
    )
    .await;
    let text = sheet_text(app.clone(), admin_bearer.clone(), own, None).await;
    assert!(text.contains("Angaben zum Zahlungsweg"), "{text:?}");
    assert!(text.contains("Konto in Deutschland"), "{text:?}");
    assert!(text.contains("Kontoinhaber/in: Anna Muster"), "{text:?}");
    assert!(text.contains("Bank: Musterbank"), "{text:?}");
    assert!(!text.contains("gesonderte Prüfung"), "{text:?}");

    // A third party pays in cash: the patient's sheet says nothing of it,
    // the payer's sheet carries the route with the hint.
    let paid =
        seed_lead_with_payment_route(&pool, &unique_tag("gwg-route-payer"), "third_party", "cash")
            .await;
    let text = sheet_text(app.clone(), admin_bearer.clone(), paid, None).await;
    assert!(!text.contains("Angaben zum Zahlungsweg"), "{text:?}");
    let text = sheet_text(app, admin_bearer, paid, Some("payer")).await;
    assert!(text.contains("Angaben zum Zahlungsweg"), "{text:?}");
    assert!(text.contains("Barzahlung"), "{text:?}");
    assert!(text.contains("gesonderte Prüfung"), "{text:?}");
}

/// Owner decision 2026-10-10: the representative and the legal guardian an
/// adult named in the cabinet each get an own identification sheet; the
/// adult's sheet keeps naming them in section 2.
#[tokio::test]
async fn gwg_identification_sheet_of_an_adults_representative_and_legal_guardian() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("gwg-adult-rep");
    let (agent, guardian) = (Uuid::new_v4(), Uuid::new_v4());
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, date_of_birth, legal_sex,
                              street_address, city, zip_code, country, citizenships,
                              qualification_status, compliance_status, intake_source,
                              trusted_contacts)
           VALUES ('Anna', 'Muster', $1, DATE '1985-02-03', 'female', 'Musterweg 1', 'Berlin',
                   '10115', 'DE', '{DE}', 'qualified', 'signed', 'staff_wizard', $2)
           RETURNING id"#,
    )
    .bind(format!("anna-{tag}@example.com"))
    .bind(json!([
        { "id": agent, "name": "Ben Vertreter", "relation": "representative",
          "birth_date": "1984-07-09", "email": format!("ben-{tag}@example.com") },
        { "id": guardian, "name": "Carla Betreuerin", "relation": "legal_guardian",
          "birth_date": "1979-01-15" },
    ]))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO lead_gwg_declarations (lead_id, has_representative, under_guardianship)
           VALUES ($1, true, true)"#,
    )
    .bind(lead_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO lead_representatives
               (lead_id, contact_id, role, contact_origin, first_name, last_name, birth_place,
                citizenships, street, zip, city, country, id_document_type, id_document_number,
                id_issuing_authority, id_issuing_country, id_valid_until)
           VALUES ($1, $2, 'authorised_representative', 'portal', 'Ben', 'Vertreter', 'München',
                   '{DE}', 'Nebenweg 2', '80331', 'München', 'DE', 'passport', 'C01X00T47',
                   'Stadt München', 'DE', DATE '2031-02-01'),
                  ($1, $3, 'legal_guardian', 'portal', 'Carla', 'Betreuerin', NULL,
                   '{AT}', 'Ringstr. 9', '1010', 'Wien', 'AT', 'id_card', 'AT7654321',
                   'Magistrat Wien', 'AT', DATE '2020-05-01')"#,
    )
    .bind(lead_id)
    .bind(agent)
    .bind(guardian)
    .execute(&pool)
    .await
    .unwrap();
    // Both uploaded a scan of the own identity document; the guardian's has
    // expired (QA 2026-10-10 A5-a).
    for person in [agent, guardian] {
        let document_id = Uuid::new_v4();
        sqlx::query(
            r#"INSERT INTO documents (
                   id, lead_id, auto_name, original_filename, art, category, status,
                   visibility, is_medical, mime_type, version_root_document_id,
                   version_number, uploaded_by
               ) VALUES (
                   $1, $2, 'Ausweis', 'ausweis.pdf', 'representative_identity', 'identity',
                   'active', 'internal', false, 'application/pdf', $1, 1, $3
               )"#,
        )
        .bind(document_id)
        .bind(lead_id)
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            r#"INSERT INTO lead_portal_uploads
                   (document_id, lead_id, uploaded_by, access_kind, kind, representative_id)
               VALUES ($1, $2, $3, 'self', 'representative_identity', $4)"#,
        )
        .bind(document_id)
        .bind(lead_id)
        .bind(admin_id)
        .bind(person)
        .execute(&pool)
        .await
        .unwrap();
    }

    let generate = |subject: Option<String>| {
        let mut body = json!({
            "template_id": "gwg_identification",
            "lead_id": lead_id,
            "language": "de",
            "status": "active"
        });
        if let Some(subject) = subject {
            body["bindings"] = json!({ "gwg_identification": { "subject": subject } });
        }
        body
    };
    let sheet_text = |subject: Option<String>| {
        let (app, bearer, body) = (app.clone(), admin_bearer.clone(), generate(subject));
        async move {
            let (status, generated) = json_request(
                &app,
                "POST",
                "/api/v1/documents/generate",
                &bearer,
                Some(body),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{generated}");
            let document_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();
            let (status, bytes) = bytes_request(
                &app,
                "GET",
                &format!("/api/v1/documents/{document_id}/download"),
                &bearer,
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            extract_pdf_text(&bytes)
        }
    };

    // The representative's own sheet: the own data in section 1, the adult
    // he acts for, the legal guardian with an own sheet.
    let text = sheet_text(Some(format!("representative:{agent}"))).await;
    assert!(text.contains("Vertreter, Ben"), "{text:?}");
    assert!(text.contains("Bevollmächtigte/r Vertreter/in"), "{text:?}");
    assert!(text.contains("Vertretene Person"), "{text:?}");
    assert!(text.contains("Anna Muster, geb. 03.02.1985"), "{text:?}");
    assert!(text.contains("09.07.1984, München"), "{text:?}");
    assert!(text.contains("Nebenweg 2, 80331 München"), "{text:?}");
    assert!(text.contains("C01X00T47"), "{text:?}");
    assert!(
        text.contains("Carla Betreuerin (Rechtliche/r Betreuer/in) (eigener Bogen)"),
        "{text:?}"
    );
    assert!(!text.contains("Behandelte Person"), "{text:?}");
    // His own scan with a current validity date.
    assert!(
        text.contains("[X] Die erforderliche Kopie/Fotografie"),
        "{text:?}"
    );
    // Section 3 (QA 2026-10-10 A5-b): he acts on behalf of the adult, who is
    // named as the beneficial owner.
    assert!(
        text.contains("[X] Der Vertragspartner handelt auf Veranlassung"),
        "{text:?}"
    );
    assert!(
        text.contains("[ ] Der Vertragspartner handelt im eigenen wirtschaftlichen Interesse"),
        "{text:?}"
    );
    assert!(
        text.contains("Name, Vorname des wirtschaftlich Berechtigten Anna Muster"),
        "{text:?}"
    );
    assert!(
        text.contains("geb. 03.02.1985; Musterweg 1, 10115 Berlin, Deutschland"),
        "{text:?}"
    );
    assert!(
        text.contains("Handeln für die vertretene Person (Angaben im Patientenformular)"),
        "{text:?}"
    );

    // The legal guardian's own sheet: her document has expired, so the copy
    // is not "gültig".
    let text = sheet_text(Some(format!("representative:{guardian}"))).await;
    assert!(
        text.contains("[ ] Die erforderliche Kopie/Fotografie"),
        "{text:?}"
    );
    assert!(text.contains("Betreuerin, Carla"), "{text:?}");
    assert!(text.contains("Rechtliche/r Betreuer/in"), "{text:?}");
    assert!(text.contains("Ringstr. 9, 1010 Wien"), "{text:?}");
    assert!(text.contains("AT7654321"), "{text:?}");
    assert!(
        text.contains("Ben Vertreter (Bevollmächtigte/r Vertreter/in) (eigener Bogen)"),
        "{text:?}"
    );

    // The adult's own sheet names both in section 2, as before.
    let text = sheet_text(None).await;
    assert!(text.contains("Muster, Anna"), "{text:?}");
    assert!(
        text.contains("Ben Vertreter (Bevollmächtigte/r Vertreter/in)"),
        "{text:?}"
    );
    assert!(
        text.contains("Carla Betreuerin (Rechtliche/r Betreuer/in)"),
        "{text:?}"
    );
    assert!(!text.contains("Vertretene Person"), "{text:?}");
    // Section 2 ticks "gültig" by the rule of section 1 (QA 2026-10-10
    // A5-a): only the representative's current document counts, not the
    // guardian's expired one; the adult has no scan of her own.
    assert_eq!(
        text.matches("[X] Die erforderliche Kopie/Fotografie")
            .count(),
        1,
        "{text:?}"
    );
    assert_eq!(
        text.matches("[ ] Die erforderliche Kopie/Fotografie")
            .count(),
        2,
        "{text:?}"
    );

    // An unknown id, and a representative the lead no longer names ("nobody
    // acts for me"), have no sheet.
    sqlx::query("UPDATE lead_gwg_declarations SET has_representative = false WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&pool)
        .await
        .unwrap();
    for subject in [
        format!("representative:{}", Uuid::new_v4()),
        format!("representative:{agent}"),
    ] {
        let (status, refused) = json_request(
            &app,
            "POST",
            "/api/v1/documents/generate",
            &admin_bearer,
            Some(generate(Some(subject.clone()))),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{subject}: {refused}"
        );
        assert_eq!(
            refused["code"], "representative_sheet_not_available",
            "{subject}: {refused}"
        );
    }
    // The legal guardian still has his.
    let text = sheet_text(Some(format!("representative:{guardian}"))).await;
    assert!(text.contains("Betreuerin, Carla"), "{text:?}");
}

/// Section 3 of a minor's parents' sheets (QA 2026-10-10 A5-b): the mother
/// who pays states her own funds in the portal, so she acts in her own
/// economic interest; the father acts for the child, who is named.
#[tokio::test]
async fn gwg_identification_sheets_of_a_minors_parents_name_the_beneficial_owner() {
    let Some((app, pool, _admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("gwg-minor-wb");
    let (sofia, jonas) = (Uuid::new_v4(), Uuid::new_v4());
    let sofia_email = format!("sofia-{tag}@example.com");
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, date_of_birth, legal_sex,
                              street_address, city, zip_code, country, citizenships,
                              qualification_status, compliance_status, intake_source,
                              trusted_contacts)
           VALUES ('Mia', 'Muster', $1, DATE '2015-06-01', 'female', 'Musterweg 1', 'Berlin',
                   '10115', 'DE', '{DE}', 'qualified', 'signed', 'staff_wizard', $2)
           RETURNING id"#,
    )
    .bind(format!("mia-{tag}@example.com"))
    .bind(json!([
        { "id": sofia, "name": "Sofia Muster", "relation": "mother",
          "email": sofia_email, "birth_date": "1985-10-01" },
        { "id": jonas, "name": "Jonas Muster", "relation": "father",
          "birth_date": "1983-02-01" },
    ]))
    .fetch_one(&pool)
    .await
    .unwrap();
    // The mother pays (same e-mail as her contact) and sent the payer's
    // questions in her section of the portal.
    sqlx::query(
        r#"INSERT INTO lead_payer_declarations (
               lead_id, payer_kind, payer_type, first_name, last_name, date_of_birth,
               country, citizenships, relationship_kind, email, source_of_funds,
               payer_informed_at, acts_on_own_account, own_account_answered, payment_method)
           VALUES ($1, 'third_party', 'person', 'Sofia', 'Muster', DATE '1985-10-01', 'DE',
                   '{DE}', 'parent', $2, 'employment', now(), true, false, 'bank_transfer')"#,
    )
    .bind(lead_id)
    .bind(&sofia_email)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO lead_payer_statements (lead_id, source, funds_sources, funds_description,
                                              declared_correct_at, submitted_at)
           VALUES ($1, 'cabinet', '{employment}', 'Gehalt als Lehrerin', now(), now())"#,
    )
    .bind(lead_id)
    .execute(&pool)
    .await
    .unwrap();

    let sheet_text = |subject: String| {
        let (app, bearer) = (app.clone(), admin_bearer.clone());
        async move {
            let (status, generated) = json_request(
                &app,
                "POST",
                "/api/v1/documents/generate",
                &bearer,
                Some(json!({
                    "template_id": "gwg_identification",
                    "lead_id": lead_id,
                    "language": "de",
                    "status": "active",
                    "bindings": { "gwg_identification": { "subject": subject } }
                })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{generated}");
            let document_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();
            let (status, bytes) = bytes_request(
                &app,
                "GET",
                &format!("/api/v1/documents/{document_id}/download"),
                &bearer,
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            extract_pdf_text(&bytes)
        }
    };

    let text = sheet_text(format!("representative:{sofia}")).await;
    assert!(text.contains("Zugleich Zahler/in"), "{text:?}");
    assert!(
        text.contains("[X] Der Vertragspartner handelt im eigenen wirtschaftlichen Interesse"),
        "{text:?}"
    );
    assert!(
        text.contains("Angaben der gesetzlichen Vertretung als Zahler/in im Patientenportal"),
        "{text:?}"
    );
    assert!(text.contains("Zahlung aus eigenen Mitteln"), "{text:?}");
    assert!(text.contains("Gehalt als Lehrerin"), "{text:?}");

    let text = sheet_text(format!("representative:{jonas}")).await;
    assert!(!text.contains("Zugleich Zahler/in"), "{text:?}");
    assert!(
        text.contains("[X] Der Vertragspartner handelt auf Veranlassung"),
        "{text:?}"
    );
    assert!(
        text.contains("Name, Vorname des wirtschaftlich Berechtigten Mia Muster"),
        "{text:?}"
    );
    assert!(
        text.contains("Handeln als gesetzliche/r Vertreter/in für das minderjährige Kind"),
        "{text:?}"
    );

    // Without the enhanced check the paying mother is not asked the payer's
    // questions (2026-10-21): she still contracts in her own name and pays,
    // so she acts in her own interest, never for the child (DEV 2026-10-22).
    sqlx::query("DELETE FROM lead_payer_statements WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&pool)
        .await
        .unwrap();
    let text = sheet_text(format!("representative:{sofia}")).await;
    assert!(
        text.contains("[X] Der Vertragspartner handelt im eigenen wirtschaftlichen Interesse"),
        "{text:?}"
    );
    assert!(
        !text.contains("[X] Der Vertragspartner handelt auf Veranlassung"),
        "{text:?}"
    );
    assert!(
        text.contains("im eigenen Namen zugunsten des Kindes"),
        "{text:?}"
    );
    assert!(
        !text.contains("Handeln als gesetzliche/r Vertreter/in für das minderjährige Kind"),
        "{text:?}"
    );
}

#[tokio::test]
async fn appointment_confirmation_autofills_clinic_and_date_from_appointment() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-appointment-autofill");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id =
        seed_provider_with_type_and_specialty(&pool, &tag, "medical", "Dermatologie").await;
    let doctor_id = seed_doctor_with_specialty(&pool, provider_id, &tag, "Endokrinologie").await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "appointment_confirmation",
            "patient_id": patient_id,
            "appointment_id": appointment_id,
            "language": "de"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "generate appointment confirmation: {body:?}"
    );
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(pdf_text.contains(&format!("Clinic {tag}")), "{pdf_text:?}");
    assert!(pdf_text.contains("Clinic Street 1"), "{pdf_text:?}");
    assert!(pdf_text.contains("15.04.2026"), "{pdf_text:?}");
    assert!(
        pdf_text.contains("Die Behandlung wurde in Deutschland begonnen"),
        "{pdf_text:?}"
    );
}

/// QA 2026-11-30 D-3: the Terminbestätigung of an order names only the
/// clinics of its medical visits; a city tour is no «Termin für Diagnostik und
/// Behandlung», and its day is not the first examination either.
#[tokio::test]
async fn order_appointment_confirmation_lists_only_medical_visits() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-appointment-medical-only");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    let clinic_id =
        seed_provider_with_type_and_specialty(&pool, &tag, "medical", "Kardiologie").await;
    let doctor_id = seed_doctor(&pool, clinic_id, &tag).await;
    let medical_id =
        seed_appointment(&pool, patient_id, clinic_id, doctor_id, admin_id, &tag).await;
    let tour_tag = format!("{tag}-tour");
    let tour_provider =
        seed_provider_with_type_and_specialty(&pool, &tour_tag, "non_medical", "Stadtführung")
            .await;
    let tour_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO appointments (
                patient_id, provider_id, appointment_type, title, date, status, created_by
           ) VALUES ($1, $2, 'non_medical', $3, '2026-04-13', 'planned', $4)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(tour_provider)
    .bind(format!("Stadtführung {tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE appointments SET order_id = $1 WHERE id = ANY($2)")
        .bind(order_id)
        .bind(vec![medical_id, tour_id])
        .execute(&pool)
        .await
        .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "appointment_confirmation",
            "patient_id": patient_id,
            "order_id": order_id,
            "language": "de"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(pdf_text.contains(&format!("Clinic {tag}")), "{pdf_text:?}");
    assert!(!pdf_text.contains(&tour_tag), "{pdf_text:?}");
    assert!(!pdf_text.contains("Stadtführung"), "{pdf_text:?}");
    assert!(pdf_text.contains("15.04.2026"), "{pdf_text:?}");
    assert!(!pdf_text.contains("13.04.2026"), "{pdf_text:?}");
}

#[tokio::test]
async fn cost_estimate_never_falls_back_to_the_order_quote_lines() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-cost-estimate-quote");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    let _quote_id = seed_quote_for_order(&pool, order_id, admin_id, &tag).await;

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "cost_estimate",
            "patient_id": patient_id,
            "order_id": order_id,
            "language": "de",
            "bindings": {
                "order_date": "2026-05-18"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
    assert_eq!(
        body["message"],
        "Enter the medical services before creating the preliminary cost calculation"
    );
    let generated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM documents WHERE order_id = $1 AND generated_template_id = 'cost_estimate'",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(generated, 0);
}

#[tokio::test]
async fn lead_cost_estimate_lists_only_the_selected_medical_work_types() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-cost-estimate-lead");
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (
                first_name, last_name, email, date_of_birth, legal_sex, created_by
           ) VALUES ('Anna', 'Kostenschaetzung', $1, DATE '1988-04-12', 'female', $2)
           RETURNING id"#,
    )
    .bind(format!("{tag}@example.test"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    // What the lead wizard used to send without work types: the agency's own line.
    let agency_bindings = json!({
        "estimate_total": "339,15 EUR",
        "service_lines": [{
            "description": "Interpreter support",
            "quantity": "1",
            "fee": "285,00 EUR / Std.",
            "line_total": "285,00 EUR",
            "vat_rate": "19"
        }]
    });
    let generate = |bindings: Value| {
        json!({
            "template_id": "cost_estimate",
            "lead_id": lead_id,
            "language": "de",
            "status": "active",
            "bindings": bindings
        })
    };

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(agency_bindings.clone())),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
    assert_eq!(
        body["message"],
        "Select medical work types before creating the preliminary cost calculation"
    );

    let code = format!("vks_{}", tag.replace('-', "_"));
    let specialization_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO medical_specializations (code, name_en, name_de, name_ru)
           VALUES ($1, 'Gastroenterology', 'Gastroenterologie', 'Гастроэнтерология')
           RETURNING id"#,
    )
    .bind(&code)
    .fetch_one(&pool)
    .await
    .unwrap();
    let work_type_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO medical_specialization_work_types (
                specialization_id, code, name_de, name_ru, min_price_eur, max_price_eur, duration_hours
           ) VALUES ($1, $2, 'Gastroskopie mit Biopsie', 'Гастроскопия с биопсией', 800, 1200, 2)
           RETURNING id"#,
    )
    .bind(specialization_id)
    .bind(&code)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO medical_specialization_work_type_assignments (work_type_id, specialization_id) VALUES ($1, $2)",
    )
    .bind(work_type_id)
    .bind(specialization_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE leads SET wizard_state = jsonb_build_object('selected_specialization_work_type_ids', jsonb_build_array($2::text)) WHERE id = $1",
    )
    .bind(lead_id)
    .bind(work_type_id.to_string())
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(agency_bindings)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(
        detail["generated_bindings"]["_cost_estimate_work_type_ids"],
        json!([work_type_id])
    );

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(pdf_text.contains("Gastroskopie mit Biopsie"), "{pdf_text}");
    // The line and the total are the same catalog range.
    assert!(pdf_text.contains("800,00 - 1.200,00 €"), "{pdf_text}");
    assert!(!pdf_text.contains("Interpreter support"), "{pdf_text}");
    assert!(!pdf_text.contains("285,00"), "{pdf_text}");
    assert!(!pdf_text.contains("339,15"), "{pdf_text}");
}

#[tokio::test]
async fn cost_estimate_manual_lines_do_not_reuse_quote_total() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-cost-estimate-manual");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    let _quote_id = seed_quote_for_order(&pool, order_id, admin_id, &tag).await;

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "cost_estimate",
            "patient_id": patient_id,
            "order_id": order_id,
            "language": "de",
            "bindings": {
                "service_lines": [
                    {"description": "Manuelle Zusatzleistung", "line_total": "99,00 EUR"}
                ]
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "generate cost estimate: {body:?}");
    let preview_html = body["preview_html"].as_str().unwrap();
    assert!(preview_html.contains("Manuelle Zusatzleistung"));
    assert!(!preview_html.contains("1428"));
    assert!(!preview_html.contains("Koordination vor stationärer Aufnahme"));
}

#[tokio::test]
async fn patient_manager_cannot_resolve_an_unassigned_patient_through_order_context() {
    let Some((app, pool, admin_id, _admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-generate-resolved-assignment");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &pm_bearer,
        Some(json!({
            "template_id": "cost_estimate",
            "order_id": order_id,
            "language": "de"
        })),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body:?}");
    assert_eq!(body["message"], "You are not assigned to this patient");
}

#[tokio::test]
async fn ceo_assistant_can_list_document_templates_but_cannot_generate_documents() {
    let Some((app, pool, admin_id, _admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-template-assistant");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");

    let (status, catalog_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/templates",
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        catalog_body["templates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == "treatment_plan")
    );

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &assistant_bearer,
        Some(json!({
            "template_id": "treatment_plan",
            "patient_id": patient_id,
            "appointment_id": appointment_id,
            "language": "de"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Insufficient permissions");
}

#[tokio::test]
async fn document_templates_are_german_only_even_when_patient_prefers_another_language() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-template-lang");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    sqlx::query("UPDATE patients SET languages = $2 WHERE id = $1")
        .bind(patient_id)
        .bind(vec!["uk".to_string(), "de".to_string()])
        .execute(&pool)
        .await
        .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "treatment_plan",
            "patient_id": patient_id,
            "appointment_id": appointment_id,
            "text_block_keys": ["fasting"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["language"], "de");
    let preview_html = body["preview_html"].as_str().unwrap();
    assert!(preview_html.contains("Untersuchungsplan"));
    assert!(preview_html.contains("Bitte nüchtern bleiben"));

    let (status, catalog_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/templates",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for template in catalog_body["templates"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["template_kind"].as_str().unwrap_or("builtin") == "builtin")
    {
        if template["id"] == "cost_estimate" {
            assert_eq!(
                template["supported_languages"],
                json!(["de", "ru", "de-ru"])
            );
        } else if template["id"] == "free_text_document" {
            assert_eq!(template["supported_languages"], json!(["de", "en", "ru"]));
        } else {
            assert_eq!(template["supported_languages"], json!(["de"]));
        }
    }

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "treatment_plan",
            "patient_id": patient_id,
            "appointment_id": appointment_id,
            "language": "uk"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["message"],
        "Language is not supported by the selected template"
    );
}

#[tokio::test]
async fn document_templates_can_replace_previous_generated_version() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-template-version");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let (status, first_body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "treatment_plan",
            "patient_id": patient_id,
            "appointment_id": appointment_id,
            "language": "de"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let first_document_id = Uuid::parse_str(first_body["id"].as_str().unwrap()).unwrap();
    assert_eq!(first_body["version_number"], 1);

    let (status, second_body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "treatment_plan",
            "patient_id": patient_id,
            "appointment_id": appointment_id,
            "language": "de",
            "replace_document_id": first_document_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let second_document_id = Uuid::parse_str(second_body["id"].as_str().unwrap()).unwrap();
    assert_eq!(second_body["version_number"], 2);
    assert_eq!(
        second_body["replaces_document_id"],
        first_document_id.to_string()
    );

    let (status, first_detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{first_document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first_detail_body["status"], "archived");
    assert_eq!(
        first_detail_body["superseded_by_document_id"],
        second_document_id.to_string()
    );
    assert_eq!(first_detail_body["is_latest_version"], false);

    let (status, second_detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{second_document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second_detail_body["version_number"], 2);
    assert_eq!(
        second_detail_body["replaces_document_id"],
        first_document_id.to_string()
    );
    assert_eq!(second_detail_body["version_count"], 2);
    assert_eq!(second_detail_body["is_latest_version"], true);

    let (status, versions_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{second_document_id}/versions"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let versions = versions_body.as_array().unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0]["id"], second_document_id.to_string());
    assert_eq!(versions[1]["id"], first_document_id.to_string());

    let (status, current_documents) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{current_documents}");
    assert_eq!(current_documents.as_array().unwrap().len(), 1);
    assert_eq!(current_documents[0]["id"], second_document_id.to_string());

    let (status, patient_documents) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/documents"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patient_documents}");
    assert_eq!(patient_documents.as_array().unwrap().len(), 1);
    assert_eq!(patient_documents[0]["id"], second_document_id.to_string());

    let (status, all_versions) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}&include_archived_versions=true"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{all_versions}");
    assert_eq!(all_versions.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn lead_document_generation_creates_a_visible_latest_version_and_archive() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("lead-doc-version");
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, created_by)
           VALUES ('Anna', 'Version', $1, $2)
           RETURNING id"#,
    )
    .bind(format!("{tag}@example.test"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (status, first) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "privacy_information",
            "lead_id": lead_id,
            "language": "de",
            "status": "active"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let first_id = Uuid::parse_str(first["id"].as_str().unwrap()).unwrap();

    let (status, second) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "privacy_information",
            "lead_id": lead_id,
            "language": "de",
            "status": "active",
            "replace_document_id": first_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    let second_id = Uuid::parse_str(second["id"].as_str().unwrap()).unwrap();
    assert_eq!(second["version_number"], 2);
    assert_eq!(second["replaces_document_id"], first_id.to_string());

    let (status, visible) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?lead_id={lead_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{visible}");
    assert_eq!(visible.as_array().unwrap().len(), 1);
    assert_eq!(visible[0]["id"], second_id.to_string());

    let (status, archive) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{second_id}/versions"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{archive}");
    assert_eq!(archive.as_array().unwrap().len(), 2);
    assert_eq!(archive[0]["id"], second_id.to_string());
    assert_eq!(archive[1]["id"], first_id.to_string());
}

#[tokio::test]
async fn generated_document_replacement_requires_exact_template_id() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-template-exact-version");
    let patient_id = seed_minor_patient(&pool, admin_id, &tag).await;

    let (status, first_body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "consent_data_release_single",
            "patient_id": patient_id,
            "language": "de",
            "bindings": {
                "child_name": "Max Mustermann",
                "child_birth_date": "2015-01-01",
                "guardian_name": "Erika Mustermann"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let first_document_id = Uuid::parse_str(first_body["id"].as_str().unwrap()).unwrap();
    assert_eq!(
        first_body["generated_template_id"],
        "consent_data_release_single"
    );

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            // The consent-form variants may replace each other (custody change,
            // QA 2026-10-12); another template never can.
            "template_id": "patient_sticker_compact",
            "patient_id": patient_id,
            "language": "de",
            "replace_document_id": first_document_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["message"],
        "Replacement document must be the same generated template type"
    );

    let (status, second_body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "consent_data_release_single",
            "patient_id": patient_id,
            "language": "de",
            "replace_document_id": first_document_id,
            "bindings": {
                "child_name": "Max Mustermann",
                "child_birth_date": "2015-01-01",
                "guardian_name": "Erika Mustermann"
            }
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "replace exact template: {second_body:?}"
    );
    assert_eq!(second_body["version_number"], 2);
    assert_eq!(
        second_body["replaces_document_id"],
        first_document_id.to_string()
    );
}

#[tokio::test]
async fn document_templates_can_generate_medication_summary_pdf_document() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-med-summary");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &format!("{tag}-medication")).await;
    let active_doctor_id = seed_doctor(&pool, provider_id, &format!("{tag}-active")).await;
    let review_doctor_id = seed_doctor(&pool, provider_id, &format!("{tag}-review")).await;

    seed_patient_medication(
        &pool,
        patient_id,
        Some(active_doctor_id),
        "",
        "Ramipril",
        "5",
        "1",
        "mg",
        "dauer",
        "aktiv",
        "Blood pressure",
        None,
    )
    .await;
    seed_patient_medication(
        &pool,
        patient_id,
        Some(review_doctor_id),
        "Metformin 500",
        "Metformin",
        "500",
        "2",
        "mg",
        "besondere",
        "pausiert",
        "Glucose control",
        Some(NaiveDate::from_ymd_opt(2026, 7, 31).unwrap()),
    )
    .await;
    seed_patient_medication(
        &pool,
        patient_id,
        None,
        "Legacy Closed Med",
        "Ibuprofen",
        "400",
        "3",
        "mg",
        "besondere",
        "abgesetzt",
        "Old pain episode",
        None,
    )
    .await;
    // The form is stored as its short code (the medication form's picker).
    sqlx::query(
        "UPDATE patient_medications SET form = 'TABL' WHERE patient_id = $1 AND wirkstoff = 'Metformin'",
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, catalog_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/templates",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        catalog_body["templates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == "medication_summary")
    );

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "medication_summary",
            "patient_id": patient_id,
            "language": "de",
            "text_block_keys": ["doctor_changes_only", "carry_updated_list"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let preview_html = body["preview_html"].as_str().unwrap();
    assert!(preview_html.contains("Medikamentenübersicht"));
    assert!(preview_html.contains("Ramipril"));
    assert!(preview_html.contains("Metformin 500"));
    assert!(preview_html.contains("Bis: 31.07.2026"));
    assert!(preview_html.contains(&format!("Doctor {tag}-active")));
    assert!(preview_html.contains("Quelle: Medikationsplan der Patientenakte."));
    assert!(!preview_html.contains("Legacy Closed Med"));
    // The form's name instead of its code (QA 2026-10-12 B3-07) and the
    // owner's term ACT-Bedeutung (commit 0809211e, QA B3-04).
    assert!(
        preview_html.contains("Darreichungsform: Tabletten"),
        "{preview_html}"
    );
    assert!(!preview_html.contains("TABL"), "{preview_html}");
    assert!(
        preview_html.contains("ACT-Bedeutung: Metformin"),
        "{preview_html}"
    );
    assert!(!preview_html.contains("Wirkstoff"), "{preview_html}");

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["art"], "medication_summary");
    assert_eq!(detail_body["mime_type"], "application/pdf");
    assert_eq!(detail_body["visibility"], "patient_visible");

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.len() > 1000);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(pdf_text.contains("Medikamentenübersicht"));
    assert!(pdf_text.contains("Bis: 31.07.2026"));
}

#[tokio::test]
async fn document_templates_can_generate_framework_contract_pdf_document() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-framework-contract");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    configure_agency_identity_profile(
        &pool,
        "Configured PDF Agency - Agentur für Patientenbetreuung",
        "Configured PDF Owner",
    )
    .await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    let _quote_id = seed_quote_for_order(&pool, order_id, admin_id, &tag).await;

    let (status, catalog_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/templates",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        catalog_body["templates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == "framework_contract")
    );

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "framework_contract",
            "patient_id": patient_id,
            "order_id": order_id,
            "language": "de",
            "text_block_keys": ["contract_scope_clause", "quote_reference_clause"],
            "bindings": {
                "contract_date": "2025-11-11",
                "party_street": "Override Str. 9",
                "party_zip": "80331",
                "party_city": "Muenchen",
                "party_country": "Deutschland",
                "party_email": "override.patient@example.test",
                "party_phone": "+49 89 123456",
                "order_sequence": 4,
                "cost_threshold": "2500",
                "extra_release_recipients": "Klinik Datenschutzstelle",
                "sign_place": "München",
                "sign_date": "2025-11-11"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let preview_html = body["preview_html"].as_str().unwrap();
    assert!(preview_html.contains("Rahmenvertrag"));
    assert!(preview_html.contains(&format!("FC-{tag}")));
    assert!(preview_html.contains(&format!("KV-{tag}")));
    assert!(preview_html.contains("Koordination vor stationärer Aufnahme"));
    assert!(preview_html.contains("Die Agentur koordiniert Organisation"));
    assert!(preview_html.contains("Advance payment before treatment"));

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["art"], "framework_contract");
    assert_eq!(detail_body["mime_type"], "application/pdf");
    assert_eq!(detail_body["visibility"], "patient_visible");

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.len() > 1000);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(pdf_text.contains("Informationsblatt zum Datenschutz"));
    assert!(!pdf_text.contains("Beschwerderecht"));
    assert!(!pdf_text.contains("Datenschutzkontakt"));
    assert!(!pdf_text.contains("Salesforce"));
    assert!(pdf_text.contains("Configured PDF Agency - Agentur für Patientenbetreuung"));
    assert!(pdf_text.contains("Configured PDF Owner"));
    for stale_identity in ["Heorhii", "Heorigii", "Hudiiev", "Hudiev"] {
        assert!(!pdf_text.contains(stale_identity), "{pdf_text:?}");
    }
    assert!(pdf_text.contains(&format!("Dokument-Nr.: FC-{tag}")));
    assert!(pdf_text.contains("§ 11 Bestandteile des Vertrages und Rangfolge"));
    assert!(pdf_text.contains("Override Str. 9 | 80331 Muenchen | Deutschland"));
    assert!(pdf_text.contains("override.patient@example.test"));
    assert!(pdf_text.contains("+49 89 123456"));
    assert!(!pdf_text.contains("4. EINZELAUFTRAG"));
    assert!(pdf_text.contains("2.500,00 €"));
    assert!(!pdf_text.contains("Klinik Datenschutzstelle"));
    assert!(!pdf_text.contains("Patientenbetreuung /"));
    assert!(!pdf_text.to_ascii_lowercase().contains("c/o"));
    assert!(!pdf_text.contains("(E-Mail-Adresse"));
}

#[tokio::test]
async fn privacy_consents_autobinds_trusted_people_without_relationships() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("trusted-contact-consent");
    let trusted_contacts = json!([
        {
            "id": Uuid::new_v4(),
            "name": "Alex Trustedperson",
            "birth_date": "1989-02-03",
            "email": "alex.trusted@example.test",
            "phone": "+49 30 123",
            "address": "Hauptstr. 2, Berlin",
            "relation": "Vater"
        },
        {
            "id": Uuid::new_v4(),
            "name": "Maria Trustedperson",
            "email": "maria.trusted@example.test",
            "phone": "+49 30 456",
            "relation": "Hut"
        }
    ]);
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (
                first_name, last_name, email, phone, date_of_birth, legal_sex,
                primary_language, country, street_address, city, zip_code,
                trusted_contacts, created_by
           ) VALUES (
                'Anna', 'Trustedcontact', $1, '+49 30 987654', DATE '1988-04-12', 'female',
                'de', 'DE', 'Musterstr. 1', 'Berlin', '10115', $2, $3
           ) RETURNING id"#,
    )
    .bind(format!("{tag}@example.test"))
    .bind(trusted_contacts)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "privacy_consents",
            "lead_id": lead_id,
            "language": "de"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let document_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let recipient_binding = detail["generated_bindings"]["extra_release_recipients"]
        .as_str()
        .unwrap();
    for expected in [
        "Alex Trustedperson",
        "03.02.1989",
        "alex.trusted@example.test",
        "+49 30 123",
        "Hauptstr. 2, Berlin",
        "Maria Trustedperson",
        "maria.trusted@example.test",
        "+49 30 456",
    ] {
        assert!(
            recipient_binding.contains(expected),
            "{recipient_binding:?}"
        );
    }
    assert!(
        !recipient_binding.contains("Vater"),
        "{recipient_binding:?}"
    );
    assert!(!recipient_binding.contains("Hut"), "{recipient_binding:?}");

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pdf_text = extract_pdf_text(&bytes);
    for expected in [
        "Alex Trustedperson",
        "03.02.1989",
        "alex.trusted@example.test",
        "+49 30 123",
        "Hauptstr. 2, Berlin",
        "Maria Trustedperson",
        "maria.trusted@example.test",
        "+49 30 456",
    ] {
        assert!(pdf_text.contains(expected), "{pdf_text:?}");
    }
    assert!(!pdf_text.contains("Vater"), "{pdf_text:?}");
    assert!(!pdf_text.contains("Hut"), "{pdf_text:?}");
}

#[tokio::test]
async fn onboarding_documents_generate_for_a_lead_with_matching_human_numbers() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("lead-onboarding-docs");
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (
                first_name, last_name, email, phone, date_of_birth, legal_sex,
                primary_language, country, street_address, city, zip_code, created_by
           ) VALUES (
                'Anna', 'Beispiel', $1, '+49 30 123456', DATE '1988-04-12', 'female',
                'de', 'DE', 'Musterstr. 1', 'Berlin', '10115', $2
           ) RETURNING id"#,
    )
    .bind(format!("{tag}@example.test"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (status, rejected_override) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "privacy_consents",
            "lead_id": lead_id,
            "language": "de",
            "manual_text": "This must not replace the fixed legal document"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        rejected_override
            .to_string()
            .contains("Structured document templates do not support free-form text overrides"),
        "{rejected_override}"
    );

    for (template_id, compliance_kind, number_prefix) in [
        ("confidentiality_release", "confidentiality_release", "SE-"),
        ("privacy_consents", "dsgvo", "EW-"),
    ] {
        let (status, generated) = json_request(
            &app,
            "POST",
            "/api/v1/documents/generate",
            &admin_bearer,
            Some(json!({
                "template_id": template_id,
                "lead_id": lead_id,
                "language": "de",
                "status": "active",
                "bindings": {
                    "extra_release_recipients": "Maria Beispiel, Vertrauenskontakt",
                    "consent_privacy": true,
                    "consent_healthcare": true,
                    "consent_provider_release": false,
                    "consent_email": true,
                    "consent_threema": true,
                    "consent_whatsapp": false,
                    "consent_telegram": true
                }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{generated}");
        let document_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();

        let (status, detail) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}"),
            &admin_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        let document_number = detail["document_number"].as_str().unwrap();
        assert!(document_number.starts_with(number_prefix), "{detail}");
        assert_eq!(detail["lead_id"], lead_id.to_string());
        assert!(detail["patient_id"].is_null());
        assert_eq!(detail["generated_template_id"], template_id);

        let (status, bytes) = bytes_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}/download"),
            &admin_bearer,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let pdf_text = extract_pdf_text(&bytes);
        assert!(pdf_text.contains(document_number));
        assert!(pdf_text.contains("Anna Beispiel"));
        assert!(!pdf_text.contains("Patientenbetreuung /"));
        assert!(!pdf_text.to_ascii_lowercase().contains("c/o"));
        assert!(!pdf_text.contains('?'));
        match template_id {
            "confidentiality_release" => {
                assert!(pdf_text.contains("Schweigepflichtsentbindung"));
                assert!(pdf_text.contains("203 StGB"));
                assert!(!pdf_text.contains("Maria Beispiel, Vertrauenskontakt"));
            }
            "privacy_consents" => {
                assert!(pdf_text.contains("Einverständniserklärung zur Datenübermittlung"));
                assert!(!pdf_text.contains("Informationsblatt zum Datenschutz"));
                assert!(pdf_text.contains("Maria Beispiel, Vertrauenskontakt"));
                assert!(pdf_text.contains("GMED-EDV-System"));
                // Empty boxes the person ticks, whatever was preselected
                // (owner decision 2026-10-11).
                assert!(!pdf_text.contains("[x]"));
                // Threema is no longer offered (owner 2026-10-30).
                assert!(!pdf_text.contains("Threema"));
                assert!(pdf_text.contains("[ ] WhatsApp-Messenger"));
                assert!(pdf_text.contains("[ ] Telegram-Messenger"));
            }
            _ => unreachable!(),
        }

        // Owner decision 2026-10-11: the generated consent is signed only with
        // proof, never by a one-click confirmation.
        let (status, refused) = json_request(
            &app,
            "POST",
            &format!("/api/v1/documents/{document_id}/mark-signed"),
            &admin_bearer,
            Some(json!({ "compliance_kind": compliance_kind })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{refused}");
        assert_eq!(refused["error"], "signature_evidence_required");
        // The scan of the signed copy ("Подписано на бумаге") is the proof.
        let (status, signed) = multipart_upload(
            &app,
            &format!("/api/v1/documents/{document_id}/paper-signature"),
            &admin_bearer,
            &[],
            "signed-scan.pdf",
            "application/pdf",
            b"%PDF-1.4 signed scan",
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{signed}");
        let signed_version = Uuid::parse_str(signed["document_id"].as_str().unwrap()).unwrap();

        let row: (String, Option<String>, bool) = sqlx::query_as(
            "SELECT status, compliance_kind, signed_at IS NOT NULL FROM documents WHERE id = $1",
        )
        .bind(signed_version)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row.0, "active");
        assert_eq!(row.1.as_deref(), Some(compliance_kind));
        assert!(row.2);
    }

    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "privacy_information",
            "lead_id": lead_id,
            "language": "de",
            "status": "active"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let privacy_information_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{privacy_information_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let document_number = detail["document_number"].as_str().unwrap();
    assert!(document_number.starts_with("DS-"), "{detail}");
    assert_eq!(detail["generated_template_id"], "privacy_information");

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{privacy_information_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(pdf_text.contains(document_number));
    assert!(pdf_text.contains("Informationsblatt zum Datenschutz"));
    assert!(!pdf_text.contains("Einverständniserklärung zur Datenübermittlung"));
    assert!(!pdf_text.contains("Patientenbetreuung /"));
    assert!(!pdf_text.to_ascii_lowercase().contains("c/o"));

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{privacy_information_id}/mark-signed"),
        &admin_bearer,
        Some(json!({ "compliance_kind": "dsgvo" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "patient_sticker_standard",
            "lead_id": lead_id,
            "language": "de"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}

#[tokio::test]
async fn document_templates_can_generate_patient_sticker_pdf_document() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-sticker");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    // Stickers render the patient id on a single line; the default ~40-char test id wraps
    // in the PDF, so the id/tag is not contiguous when extracted. Use a short, realistic
    // MRN and assert on it instead of the full tag.
    let short_pid = format!("PT-{}", &tag[tag.len().saturating_sub(6)..]);
    sqlx::query("UPDATE patients SET patient_id = $2 WHERE id = $1")
        .bind(patient_id)
        .bind(&short_pid)
        .execute(&pool)
        .await
        .unwrap();
    configure_patient_label_profile(&pool, patient_id).await;

    let (status, catalog_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/templates",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        catalog_body["templates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == "patient_sticker_standard")
    );

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "patient_sticker_standard",
            "patient_id": patient_id,
            "language": "de",
            "bindings": {
                "kt1": "SZ",
                "kt2": "BG",
                "cost_code": "FRA"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let preview_html = body["preview_html"].as_str().unwrap();
    // The sticker now mirrors the reference label: ID line, "Lastname, Firstname",
    // "geb. am", KT1/KT2 cost-bearer labels and the agency block — the non-reference
    // format eyebrow, Versicherer (insurance) and Land (country) lines were removed.
    assert!(preview_html.contains("ID:"));
    assert!(preview_html.contains("geb. am"));
    assert!(preview_html.contains("KT1: SZ"));
    assert!(preview_html.contains("KT2: BG"));
    assert!(preview_html.contains("FRA"));
    assert!(preview_html.contains("Configured Label Agency"));
    assert!(preview_html.contains("Configured Label Owner"));
    assert!(preview_html.contains("Agency Street 1"));
    assert!(preview_html.contains("PT-"));

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["art"], "patient_sticker");
    assert_eq!(detail_body["category"], "administrative");
    assert_eq!(detail_body["mime_type"], "application/pdf");
    assert_eq!(detail_body["visibility"], "internal");
    assert_eq!(detail_body["data_sensitivity"], "Patient Identity");

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.len() > 500);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(pdf_text.contains("ID:"));
    assert!(pdf_text.contains("PT-"));
    assert!(pdf_text.contains(&short_pid));
    assert!(pdf_text.contains("KT1: SZ"));
    assert!(pdf_text.contains("KT2: BG"));
    assert!(pdf_text.contains("FRA"));
    assert!(pdf_text.contains("Configured Label Agency"));
    assert!(pdf_text.contains("Configured Label Owner"));
    assert!(pdf_text.contains("Agency Street 1"));
}

#[tokio::test]
async fn document_templates_can_generate_visa_invitation_pdf_document() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-visa");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    // ISO codes as the card stores them; no country of residence recorded,
    // so the letter names the address country (QA 2026-10-11 B-20).
    sqlx::query(
        r#"UPDATE patients
           SET nationality = 'UA',
               residence_country = NULL,
               address_country = 'DE'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, catalog_body) = json_request(
        &app,
        "GET",
        "/api/v1/documents/templates",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let templates = catalog_body["templates"].as_array().unwrap();
    assert!(
        templates
            .iter()
            .any(|item| item["id"] == "visa_invitation_letter" && item["lead_only"] == false)
    );
    // The lead's templates are marked, so the patient dialog can hide them.
    for lead_template in [
        "gwg_identification",
        "lead_self_disclosure",
        "payer_self_disclosure",
        "patient_payer_statement",
        "payer_cost_estimate",
    ] {
        assert!(
            templates
                .iter()
                .any(|item| item["id"] == lead_template && item["lead_only"] == true),
            "{lead_template}"
        );
    }

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "visa_invitation_letter",
            "patient_id": patient_id,
            "appointment_id": appointment_id,
            "language": "de",
            "bindings": {
                "passport_number": "MA1234567",
                "passport_valid_until": "2050-01-01",
                "recipient_block": "An das Generalkonsulat\nVisastelle",
                "clinics": [
                    {"name": "Klinik München", "address": "Musterstr. 1, München"}
                ],
                "contact_phones": "0176 9999999",
                "sign_place": "München",
                "sign_date": "2025-11-19"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let preview_html = body["preview_html"].as_str().unwrap();
    assert!(preview_html.contains("Einladungsschreiben (Visum)"));
    assert!(preview_html.contains("Ukraine"));
    assert!(preview_html.contains("Deutschland"));
    assert!(preview_html.contains("Staatsangehörigkeit"));
    assert!(preview_html.contains("Reisepass Nr.: MA1234567"));
    assert!(preview_html.contains("Klinik München"));
    assert!(preview_html.contains("0176 9999999"));
    assert!(
        preview_html.contains("Dieses Schreiben dient zur Vorlage bei Botschaft oder Konsulat")
    );

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["art"], "visa_invitation");
    assert_eq!(detail_body["mime_type"], "application/pdf");
    assert_eq!(detail_body["visibility"], "patient_visible");

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.len() > 1000);
    let pdf_text = extract_pdf_text(&bytes);
    assert!(pdf_text.contains("An das Generalkonsulat"));
    assert!(pdf_text.contains("Visastelle"));
    assert!(pdf_text.contains("München, 19.11.2025"));
    assert!(pdf_text.contains("Reisepass Nr.: MA1234567"));
    assert!(pdf_text.contains("gültig bis 01.01.2050"));
    assert!(
        pdf_text.contains("Staatsangehörigkeit: Ukraine"),
        "{pdf_text}"
    );
    assert!(pdf_text.contains("Wohnsitzland: Deutschland"), "{pdf_text}");
    assert!(!pdf_text.contains(": n/a"), "{pdf_text}");
    assert!(!pdf_text.contains("Nationalität: UA"), "{pdf_text}");
    // A generated document gets the readable number of every document.
    let visa_number = detail_number(&pool, document_id).await;
    assert!(
        is_sequential_document_number(&visa_number, "DOC"),
        "{visa_number}"
    );
    assert!(pdf_text.contains("Klinik München"));
    assert!(pdf_text.contains("0176 9999999"));

    let (status, extraction_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/text-extraction"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(extraction_body["status"], "completed");
    assert_eq!(extraction_body["method"], "pdf_text");
    let extracted_text = extraction_body["extracted_text"]
        .as_str()
        .unwrap_or_default();
    assert!(
        extracted_text.contains("MA1234567"),
        "visa passport number must be available for edit prefill; got: {extracted_text:?}"
    );
    assert!(
        extracted_text.contains("01.01.2050"),
        "visa passport validity must be available for edit prefill; got: {extracted_text:?}"
    );
}

#[tokio::test]
async fn confirmed_appointment_auto_sends_only_flagged_provider_template_once_to_patient_portal() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-template-auto-send");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;

    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
           VALUES ($1, $2, 'execution', 'active', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE appointments SET order_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let appointment_ctx = sqlx::query(
        r#"SELECT order_id, provider_id, doctor_id, appointment_type, status
           FROM appointments
           WHERE id = $1"#,
    )
    .bind(appointment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        appointment_ctx
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap(),
        Some(order_id)
    );
    assert_eq!(
        appointment_ctx
            .try_get::<Option<Uuid>, _>("provider_id")
            .unwrap(),
        Some(provider_id)
    );
    assert_eq!(
        appointment_ctx
            .try_get::<Option<Uuid>, _>("doctor_id")
            .unwrap(),
        Some(doctor_id)
    );
    assert_eq!(
        appointment_ctx
            .try_get::<String, _>("appointment_type")
            .unwrap(),
        "medical"
    );

    for (label, auto_send) in [("Auto prep enabled", true), ("Auto prep disabled", false)] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/providers/{provider_id}/templates"),
            &admin_bearer,
            Some(json!({
                "label": format!("{label} {tag}"),
                "description": "Preparation instructions",
                "doctor_id": doctor_id,
                "art": "prep_instruction",
                "category": "partner_clinic",
                "default_auto_name": format!("{label} {tag}"),
                "default_status": "active",
                "default_visibility": "patient_visible",
                "is_medical": true,
                "is_active": true,
                "auto_send_on_confirmed_appointment": auto_send,
                "supported_languages": ["de"],
                "body_de": "Hallo {patient_name}, bitte erscheinen Sie zu {appointment_title} am {appointment_date}.".to_string()
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "template create body: {body}");
    }

    let auto_send_templates: i64 = sqlx::query_scalar(
        r#"SELECT count(*)::bigint
           FROM provider_templates
           WHERE provider_id = $1
             AND auto_send_on_confirmed_appointment = true"#,
    )
    .bind(provider_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(auto_send_templates, 1);
    let matching_auto_send_templates: i64 = sqlx::query_scalar(
        r#"SELECT count(*)::bigint
           FROM provider_templates
           WHERE provider_id = $1
             AND is_active = true
             AND auto_send_on_confirmed_appointment = true
             AND (doctor_id IS NULL OR doctor_id = $2)"#,
    )
    .bind(provider_id)
    .bind(doctor_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(matching_auto_send_templates, 1);

    let confirm_path = format!("/api/v1/appointments/{appointment_id}/status");
    let ((first_status, first_body), (second_status, second_body)) = tokio::join!(
        json_request(
            &app,
            "POST",
            &confirm_path,
            &admin_bearer,
            Some(json!({ "status": "confirmed" })),
        ),
        json_request(
            &app,
            "POST",
            &confirm_path,
            &admin_bearer,
            Some(json!({ "status": "confirmed" })),
        ),
    );
    // The row lock serialises the two confirms: one changes the status and
    // delivers the template, the other finds the appointment confirmed
    // already and changes nothing.
    let mut delivering_confirms = 0;
    for (status, body) in [
        (first_status, first_body.clone()),
        (second_status, second_body.clone()),
    ] {
        assert_eq!(status, StatusCode::OK, "status body: {body}");
        assert_eq!(
            body["auto_preparation_documents"]["error_count"], 0,
            "status body: {body}"
        );
        if body["affected_count"] == 1 {
            assert_eq!(
                body["auto_preparation_documents"]["templates_matched"], 1,
                "status body: {body}"
            );
            delivering_confirms += 1;
        } else {
            assert_eq!(body["affected_count"], 0, "status body: {body}");
        }
    }
    assert_eq!(
        delivering_confirms, 1,
        "status bodies: {first_body} / {second_body}"
    );

    let auto_documents = sqlx::query(
        r#"SELECT id, visibility, ursprung
           FROM documents
           WHERE appointment_id = $1
             AND ursprung LIKE 'auto_preparation:%'
           ORDER BY created_at"#,
    )
    .bind(appointment_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        auto_documents.len(),
        1,
        "expected exactly one flagged template delivery"
    );
    let document_id = auto_documents[0].try_get::<Uuid, _>("id").unwrap();
    assert_eq!(
        auto_documents[0]
            .try_get::<String, _>("visibility")
            .unwrap(),
        "patient_visible"
    );

    let share_count: i64 = sqlx::query_scalar(
        r#"SELECT count(*)::bigint
           FROM document_shares
           WHERE document_id = $1
             AND revoked_at IS NULL"#,
    )
    .bind(document_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(share_count, 1);

    let delivery_count: i64 = sqlx::query_scalar(
        r#"SELECT count(*)::bigint
           FROM appointment_provider_template_deliveries
           WHERE appointment_id = $1
             AND delivery_status = 'delivered'"#,
    )
    .bind(appointment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(delivery_count, 1);

    let patient_bearer = auth_header_for(patient_user_id, "patient");
    let (status, portal_body) =
        json_request(&app, "GET", "/api/v1/me/documents", &patient_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = portal_body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], document_id.to_string());

    let (status, body) = json_request(
        &app,
        "POST",
        &confirm_path,
        &admin_bearer,
        Some(json!({ "status": "confirmed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "repeat confirm body: {body}");

    let document_count_after_repeat: i64 = sqlx::query_scalar(
        r#"SELECT count(*)::bigint
           FROM documents
           WHERE appointment_id = $1
             AND ursprung LIKE 'auto_preparation:%'
             AND status <> 'archived'"#,
    )
    .bind(appointment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(document_count_after_repeat, 1);

    let share_count_after_repeat: i64 = sqlx::query_scalar(
        r#"SELECT count(*)::bigint
           FROM document_shares
           WHERE document_id = $1
             AND revoked_at IS NULL"#,
    )
    .bind(document_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(share_count_after_repeat, 1);
}

#[tokio::test]
async fn document_json_reports_no_active_patient_portal_user_and_release_conflicts() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("doc-portal-no-user");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &tag,
    )
    .await;
    // With a stored file the release is refused for the missing portal
    // login, not for a missing file.
    store_synthetic_file(&pool, document_id).await;
    let document_id = document_id.to_string();

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let list_item = list_body
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_str() == Some(document_id.as_str()))
        .unwrap();
    assert_eq!(list_item["has_active_patient_portal_user"], false);

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["has_active_patient_portal_user"], false);

    let (status, release_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/portal-release"),
        &admin_bearer,
        Some(json!({
            "channel": "patient_portal",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        release_body["message"],
        "No active patient portal user is linked to this patient"
    );

    let (status, refreshed_detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(refreshed_detail_body["visibility"], "released_internal");
    assert_eq!(
        refreshed_detail_body["has_active_patient_portal_user"],
        false
    );
}

#[tokio::test]
async fn document_can_be_released_to_patient_portal_and_confirmed_from_me_workspace() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("doc-portal");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;

    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("appointment_id", appointment_id.to_string()),
            ("auto_name", format!("Portal packet {tag}")),
            ("art", "arztbrief".to_string()),
            ("category", "medical".to_string()),
            ("status", "active".to_string()),
            ("visibility", "released_internal".to_string()),
            ("is_medical", "true".to_string()),
        ],
        "portal-packet.pdf",
        "application/pdf",
        b"%PDF-patient-portal%",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = upload_body["id"].as_str().unwrap().to_string();

    let (status, staff_list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let staff_list_item = staff_list_body
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_str() == Some(document_id.as_str()))
        .unwrap();
    assert_eq!(staff_list_item["has_active_patient_portal_user"], true);

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["has_active_patient_portal_user"], true);

    let (status, release_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/portal-release"),
        &admin_bearer,
        Some(json!({
            "channel": "patient_portal",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(release_body["visibility"], "patient_visible");
    assert_eq!(release_body["created_share_count"], 1);

    let patient_bearer = auth_header_for(patient_user_id, "patient");

    let (status, list_body) =
        json_request(&app, "GET", "/api/v1/me/documents", &patient_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = list_body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], document_id);
    assert_eq!(items[0]["requires_confirmation"], true);
    assert_eq!(items[0]["confirmed"], false);

    let (status, confirm_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/documents/{document_id}/confirm"),
        &patient_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(confirm_body["confirmed"], true);

    let (status, refreshed_body) =
        json_request(&app, "GET", "/api/v1/me/documents", &patient_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = refreshed_body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["confirmed"], true);

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/me/documents/{document_id}/download"),
        &patient_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&bytes).contains("%PDF-patient-portal%"));
}

#[tokio::test]
async fn revoking_patient_portal_release_hides_document_from_me_workspace() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("doc-portal-revoke");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;

    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("appointment_id", appointment_id.to_string()),
            ("auto_name", format!("Portal revoke {tag}")),
            ("art", "arztbrief".to_string()),
            ("category", "medical".to_string()),
            ("status", "active".to_string()),
            ("visibility", "released_internal".to_string()),
            ("is_medical", "true".to_string()),
        ],
        "portal-revoke.pdf",
        "application/pdf",
        b"%PDF-patient-revoke%",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let document_id = upload_body["id"].as_str().unwrap().to_string();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/portal-release"),
        &admin_bearer,
        Some(json!({
            "channel": "patient_portal",
            "requires_confirmation": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let patient_bearer = auth_header_for(patient_user_id, "patient");
    let (status, list_body) =
        json_request(&app, "GET", "/api/v1/me/documents", &patient_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_body.as_array().unwrap().len(), 1);

    let (status, revoke_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/portal-release/revoke"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(revoke_body["revoked_share_count"], 1);

    let (status, refreshed_body) =
        json_request(&app, "GET", "/api/v1/me/documents", &patient_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(refreshed_body.as_array().unwrap().is_empty());

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/me/documents/{document_id}/download"),
        &patient_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["message"], "Document not found");
}

/// Owner 2026-11-11 (QA F4): a new version of a document released to the
/// patient is released at once, with one «document released» notice; a
/// document never released, or whose release staff revoked, is not.
#[tokio::test]
async fn a_new_version_of_a_released_document_is_released_automatically() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-portal-version");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let patient_bearer = auth_header_for(patient_user_id, "patient");

    let generate = |appointment_id: Uuid, replace: Option<String>| {
        let app = app.clone();
        let admin_bearer = admin_bearer.clone();
        async move {
            // Active: a draft is not released to the portal.
            let mut body = json!({
                "template_id": "treatment_plan",
                "patient_id": patient_id,
                "appointment_id": appointment_id,
                "language": "de",
                "status": "active"
            });
            if let Some(replace) = replace {
                body["replace_document_id"] = json!(replace);
            }
            let (status, body) = json_request(
                &app,
                "POST",
                "/api/v1/documents/generate",
                &admin_bearer,
                Some(body),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body["id"].as_str().unwrap().to_string()
        }
    };
    let release = |document_id: String| {
        let app = app.clone();
        let admin_bearer = admin_bearer.clone();
        async move {
            let (status, body) = json_request(
                &app,
                "POST",
                &format!("/api/v1/documents/{document_id}/portal-release"),
                &admin_bearer,
                Some(json!({ "channel": "patient_portal", "requires_confirmation": false })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    let portal_ids = || {
        let app = app.clone();
        let patient_bearer = patient_bearer.clone();
        async move {
            let (status, body) =
                json_request(&app, "GET", "/api/v1/me/documents", &patient_bearer, None).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body.as_array()
                .unwrap()
                .iter()
                .filter_map(|item| item["id"].as_str().map(str::to_string))
                .collect::<Vec<_>>()
        }
    };
    let notices = |document_id: String| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM user_notifications WHERE user_id = $1 AND kind = 'document_release' AND entity_id = $2::uuid",
            )
            .bind(patient_user_id)
            .bind(document_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };

    // Released v1 → regenerated v2 is in the portal without a staff release.
    let released_visit = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("{tag}-a"),
    )
    .await;
    let v1 = generate(released_visit, None).await;
    release(v1.clone()).await;
    let v2 = generate(released_visit, Some(v1.clone())).await;
    let visible = portal_ids().await;
    assert!(visible.contains(&v2), "{visible:?}");
    assert!(!visible.contains(&v1), "{visible:?}");
    assert_eq!(notices(v2.clone()).await, 1);

    // A release staff revoked is not followed by the next version.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{v2}/portal-release/revoke"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let v3 = generate(released_visit, Some(v2.clone())).await;
    assert!(!portal_ids().await.contains(&v3));
    assert_eq!(notices(v3).await, 0);

    // A document never released: its new version stays hidden. A second
    // visit of the same patient needs another day (no overlapping visits).
    let hidden_visit = seed_appointment_on(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("{tag}-b"),
        "2026-04-16",
    )
    .await;
    let u1 = generate(hidden_visit, None).await;
    let u2 = generate(hidden_visit, Some(u1.clone())).await;
    let visible = portal_ids().await;
    assert!(
        !visible.contains(&u1) && !visible.contains(&u2),
        "{visible:?}"
    );
    assert_eq!(notices(u2).await, 0);
}

/// QA 2026-10-31: a withdrawn document does not come back. Staff withdraw it
/// while one parent's assignment has ended; that parent's share ends too, the
/// visibility goes back, and a login linked later does not get it either.
#[tokio::test]
async fn a_withdrawn_portal_release_ends_for_every_login_and_stays_withdrawn() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-portal-withdrawn");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let mother = seed_user(&pool, &format!("{tag}-mother"), "patient").await;
    let father = seed_user(&pool, &format!("{tag}-father"), "patient").await;
    seed_patient_assignment(&pool, patient_id, mother, admin_id).await;
    seed_patient_assignment(&pool, patient_id, father, admin_id).await;
    let (document_id, _) = upload_stored_pdf(
        &app,
        &admin_bearer,
        patient_id,
        "arztbrief",
        &format!("Withdrawn {tag}"),
        &pool,
    )
    .await;
    let path = format!("/api/v1/documents/{document_id}/portal-release");
    let (status, body) = json_request(
        &app,
        "POST",
        &path,
        &admin_bearer,
        Some(json!({ "requires_confirmation": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["created_share_count"], 2, "{body}");
    sqlx::query(
        "UPDATE patient_assignments SET revoked_at = now() WHERE patient_id = $1 AND user_id = $2",
    )
    .bind(patient_id)
    .bind(father)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) =
        json_request(&app, "POST", &format!("{path}/revoke"), &admin_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["revoked_share_count"], 2, "{body}");
    let visibility: String = sqlx::query_scalar("SELECT visibility FROM documents WHERE id = $1")
        .bind(document_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(visibility, "internal");
    let audit_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'revoke_document_from_patient_portal' AND entity_id = $1",
    )
    .bind(document_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit_rows, 1);

    // The father's access returns: nothing with it.
    seed_patient_assignment(&pool, patient_id, father, admin_id).await;
    let (status, list) = json_request(
        &app,
        "GET",
        "/api/v1/me/documents",
        &auth_header_for(father, "patient"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list, json!([]), "{list}");
}

/// QA 2026-10-31: the signed version replaces the source in the portal, with
/// the source's release; an archived document is no longer handed out.
#[tokio::test]
async fn a_paper_signature_moves_the_portal_release_to_the_signed_version() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-portal-signed");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let login = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, login, admin_id).await;
    let bearer = auth_header_for(login, "patient");

    let (status, consent) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "privacy_consents",
            "patient_id": patient_id,
            "language": "de",
            "status": "active"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{consent}");
    let source_id = consent["id"].as_str().unwrap().to_string();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{source_id}/portal-release"),
        &admin_bearer,
        Some(json!({ "requires_confirmation": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, confirmed) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/documents/{source_id}/confirm"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{confirmed}");

    let (status, signed) = multipart_upload(
        &app,
        &format!("/api/v1/documents/{source_id}/paper-signature"),
        &admin_bearer,
        &[],
        "signed-consent.pdf",
        "application/pdf",
        b"%PDF-1.4 signed consent scan",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    let signed_id = signed["document_id"].as_str().unwrap().to_string();

    let (status, list) = json_request(&app, "GET", "/api/v1/me/documents", &bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let items = list.as_array().unwrap();
    assert_eq!(items.len(), 1, "{list}");
    assert_eq!(items[0]["id"], signed_id, "{list}");
    // The confirmation was for the unsigned file.
    assert_eq!(items[0]["requires_confirmation"], true, "{list}");
    assert_eq!(items[0]["confirmed"], false, "{list}");
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/me/documents/{source_id}/download"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/me/documents/{signed_id}/download"),
        &bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&bytes).contains("signed consent scan"));

    // Archived in the staff's document form, it leaves the portal.
    sqlx::query("UPDATE documents SET status = 'archived' WHERE id = $1::uuid")
        .bind(&signed_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, list) = json_request(&app, "GET", "/api/v1/me/documents", &bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list, json!([]), "{list}");
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/me/documents/{signed_id}/download"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// QA 2026-10-31, Art. 18 DSGVO: confirming the appointment of a restricted
/// patient stays possible, but files and releases nothing automatically.
#[tokio::test]
async fn a_restricted_patient_gets_no_automatic_preparation_documents() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-template-restricted");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
           VALUES ($1, $2, 'execution', 'active', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE appointments SET order_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/templates"),
        &admin_bearer,
        Some(json!({
            "label": format!("Auto prep {tag}"),
            "description": "Preparation instructions",
            "doctor_id": doctor_id,
            "art": "prep_instruction",
            "category": "partner_clinic",
            "default_auto_name": format!("Auto prep {tag}"),
            "default_status": "active",
            "default_visibility": "patient_visible",
            "is_medical": true,
            "is_active": true,
            "auto_send_on_confirmed_appointment": true,
            "supported_languages": ["de"],
            "body_de": "Hallo {patient_name}, bitte erscheinen Sie zu {appointment_title}.".to_string()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    sqlx::query(
        r#"UPDATE patients
           SET legal_status = COALESCE(legal_status, '{}'::jsonb)
                              || '{"processing_restricted": true}'::jsonb
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/status"),
        &admin_bearer,
        Some(json!({ "status": "confirmed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["auto_preparation_documents"]["templates_matched"], 0,
        "{body}"
    );
    assert_eq!(
        body["auto_preparation_documents"]["error_count"], 0,
        "{body}"
    );
    let (documents, shares): (i64, i64) = sqlx::query_as(
        r#"SELECT count(*),
                  (SELECT count(*) FROM document_shares ds
                   JOIN documents d ON d.id = ds.document_id WHERE d.patient_id = $1)
           FROM documents WHERE patient_id = $1"#,
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((documents, shares), (0, 0));
}

#[tokio::test]
async fn deleting_unshared_document_file_removes_stored_file() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-delete-file");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let (status, upload) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("auto_name", format!("Delete file {tag}")),
            ("art", "arztbrief".to_string()),
            ("category", "medical".to_string()),
            ("status", "active".to_string()),
            ("visibility", "internal".to_string()),
            ("is_medical", "true".to_string()),
        ],
        "delete-file.pdf",
        "application/pdf",
        b"%PDF-delete-file%",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{upload}");
    let document_id = Uuid::parse_str(upload["id"].as_str().unwrap()).unwrap();
    let storage_key: String = sqlx::query_scalar("SELECT storage_key FROM documents WHERE id = $1")
        .bind(document_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let stored_path = FsPath::new("uploads/documents").join(&storage_key);
    assert!(stored_path.exists());
    // At rest the blob is sealed with the key registry, not stored as uploaded.
    let stored_bytes = std::fs::read(&stored_path).unwrap();
    assert!(
        stored_bytes.starts_with(b"GMEDENC2"),
        "document blob is not sealed with authenticated GMEDENC2 envelope"
    );

    let (status, deleted) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/delete"),
        &admin_bearer,
        Some(json!({ "reason": "Uploaded wrong binary" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["document"]["has_stored_file"], false);
    assert!(deleted["document"]["file_deleted_at"].is_string());
    assert!(!stored_path.exists());
}

/// QA B-16: deleting the stored file deletes what was derived from it (the
/// extracted text, translation texts, clinical import drafts, the naming
/// result) and keeps the metadata and history; the file-less, archived
/// document is not released to the portal (localised refusal code).
#[tokio::test]
async fn deleting_a_document_file_removes_its_text_translations_and_drafts() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-delete-derived");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let (status, upload) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("auto_name", format!("Arztbrief {tag}")),
            ("art", "arztbrief".to_string()),
            ("category", "medical".to_string()),
            ("status", "active".to_string()),
            ("visibility", "internal".to_string()),
            ("is_medical", "true".to_string()),
        ],
        "arztbrief-synthetic.pdf",
        "application/pdf",
        b"%PDF-derived-content%",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{upload}");
    let document_id = Uuid::parse_str(upload["id"].as_str().unwrap()).unwrap();

    // What the system derived from the file: the extracted text, a
    // translation request and a stored translation, a clinical import draft
    // and the automatic naming result.
    sqlx::query(
        r#"UPDATE documents
           SET extracted_text = 'Diagnosen: I10. Medikation: Ramipril 5 mg.',
               text_extraction_status = 'completed',
               text_extraction_method = 'pdf_text',
               text_extracted_at = now()
           WHERE id = $1"#,
    )
    .bind(document_id)
    .execute(&pool)
    .await
    .unwrap();
    let translation_request_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO document_translation_requests (
                document_id, patient_id, requested_language, requested_by, status,
                source_text, translated_text
           ) VALUES ($1, $2, 'ru', $3, 'in_progress', 'Diagnosen: I10', 'Диагнозы: I10')
           RETURNING id"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO document_translations (
                document_id, target_language, provider, source_text, translated_text, created_by
           ) VALUES ($1, 'ru', 'manual', 'Diagnosen: I10', 'Диагнозы: I10', $2)"#,
    )
    .bind(document_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let import_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO clinical_document_imports (patient_id, document_id, requested_by, status, draft)
           VALUES ($1, $2, $3, 'review_required',
                   '{"candidates":[{"text":"Ramipril 5 mg"}],"warnings":[]}'::jsonb)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(document_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO document_auto_naming_jobs (
                document_id, provisional_auto_name, requested_by, status, result
           ) VALUES ($1, 'Arztbrief', $2, 'completed', '{"person": "Anna Muster"}'::jsonb)
           ON CONFLICT (document_id) DO UPDATE SET result = EXCLUDED.result, status = 'completed'"#,
    )
    .bind(document_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, deleted) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/delete"),
        &admin_bearer,
        Some(json!({ "reason": "Synthetic file from a rejected import" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");

    // The text is gone from the API and the database; the metadata stays.
    let (status, extraction) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/text-extraction"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{extraction}");
    assert!(extraction["extracted_text"].is_null(), "{extraction}");
    let (auto_name, extracted_text): (String, Option<String>) =
        sqlx::query_as("SELECT auto_name, extracted_text FROM documents WHERE id = $1")
            .bind(document_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(auto_name, format!("Arztbrief {tag}"));
    assert_eq!(extracted_text, None);
    let (request_status, source_text, translated_text): (String, Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT status, source_text, translated_text FROM document_translation_requests WHERE id = $1",
        )
        .bind(translation_request_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        (request_status.as_str(), source_text, translated_text),
        ("cancelled", None, None)
    );
    let (stored_source, stored_translation): (Option<String>, String) = sqlx::query_as(
        "SELECT source_text, translated_text FROM document_translations WHERE document_id = $1",
    )
    .bind(document_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((stored_source, stored_translation.as_str()), (None, ""));
    let (import_status, draft): (String, Value) =
        sqlx::query_as("SELECT status, draft FROM clinical_document_imports WHERE id = $1")
            .bind(import_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(import_status, "failed");
    assert_eq!(draft, json!({ "candidates": [], "warnings": [] }));
    let naming_result: Value =
        sqlx::query_scalar("SELECT result FROM document_auto_naming_jobs WHERE document_id = $1")
            .bind(document_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(naming_result, json!({}));

    // The archived, file-less document is not released to the portal.
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/portal-release"),
        &admin_bearer,
        Some(json!({ "requires_confirmation": false })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "document_archived_not_releasable");
}

/// Uploads a synthetic PDF for the patient and returns the document and its
/// stored file.
async fn upload_stored_pdf(
    app: &axum::Router,
    bearer: &str,
    patient_id: Uuid,
    art: &str,
    name: &str,
    pool: &PgPool,
) -> (Uuid, std::path::PathBuf) {
    let (status, upload) = multipart_upload(
        app,
        "/api/v1/documents/upload",
        bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("auto_name", name.to_string()),
            ("art", art.to_string()),
            ("category", "medical".to_string()),
            ("status", "active".to_string()),
            ("visibility", "internal".to_string()),
            ("is_medical", "true".to_string()),
        ],
        &format!("{art}.pdf"),
        "application/pdf",
        b"%PDF-1.4 synthetic",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{upload}");
    let document_id = Uuid::parse_str(upload["id"].as_str().unwrap()).unwrap();
    let storage_key: String = sqlx::query_scalar("SELECT storage_key FROM documents WHERE id = $1")
        .bind(document_id)
        .fetch_one(pool)
        .await
        .unwrap();
    let stored_path = FsPath::new("uploads/documents").join(&storage_key);
    assert!(stored_path.exists());
    (document_id, stored_path)
}

/// Gives a metadata-only document row a stored synthetic file.
async fn store_synthetic_file(pool: &PgPool, document_id: Uuid) {
    let storage_key = format!("{document_id}_synthetic.pdf");
    std::fs::create_dir_all("uploads/documents").unwrap();
    std::fs::write(
        FsPath::new("uploads/documents").join(&storage_key),
        b"%PDF-1.4 synthetic",
    )
    .unwrap();
    sqlx::query("UPDATE documents SET storage_key = $2, file_size = 18 WHERE id = $1")
        .bind(document_id)
        .bind(&storage_key)
        .execute(pool)
        .await
        .unwrap();
}

/// A translation generated as a document of its own (and its second version)
/// is derived content of the source: deleting the source's file deletes the
/// translation's file and texts with it. A translation that was sent or signed
/// is delivery evidence: then the source's file is not deleted either, with a
/// code the UI translates.
#[tokio::test]
async fn deleting_a_document_file_deletes_its_translation_documents_too() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-delete-translation");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let (source, source_path) = upload_stored_pdf(
        &app,
        &admin_bearer,
        patient_id,
        "arztbrief",
        &format!("Arztbrief {tag}"),
        &pool,
    )
    .await;
    let (translation, translation_path) = upload_stored_pdf(
        &app,
        &admin_bearer,
        patient_id,
        "translated_document",
        &format!("Translation RU - Arztbrief {tag}"),
        &pool,
    )
    .await;
    let (translation_v2, translation_v2_path) = upload_stored_pdf(
        &app,
        &admin_bearer,
        patient_id,
        "translated_document",
        &format!("Translation RU - Arztbrief {tag} v2"),
        &pool,
    )
    .await;
    // The second version of the translation replaces the first; the stored
    // translation links the latest one, as the translation workspace does.
    sqlx::query(
        r#"UPDATE documents
           SET version_root_document_id = $2, replaces_document_id = $2, version_number = 2
           WHERE id = $1"#,
    )
    .bind(translation_v2)
    .bind(translation)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE documents
           SET generated_manual_text = 'Диагнозы: I10', extracted_text = 'Диагнозы: I10',
               text_extraction_status = 'completed'
           WHERE id = ANY($1)"#,
    )
    .bind(vec![translation, translation_v2])
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO document_translations (
                document_id, target_language, provider, source_text, translated_text,
                translated_document_id, created_by
           ) VALUES ($1, 'ru', 'manual', 'Diagnosen: I10', 'Диагнозы: I10', $2, $3)"#,
    )
    .bind(source)
    .bind(translation_v2)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, deleted) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{source}/delete"),
        &admin_bearer,
        Some(json!({ "reason": "Synthetic file uploaded to the wrong patient" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert!(!source_path.exists());
    for (document_id, path) in [
        (translation, &translation_path),
        (translation_v2, &translation_v2_path),
    ] {
        assert!(!path.exists(), "translation file {document_id}");
        let row = sqlx::query(
            r#"SELECT status, storage_key, file_deleted_at, file_deleted_by, file_delete_reason,
                      generated_manual_text, extracted_text
               FROM documents WHERE id = $1"#,
        )
        .bind(document_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row.get::<String, _>("status"), "archived");
        assert_eq!(row.get::<Option<String>, _>("storage_key"), None);
        assert!(
            row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("file_deleted_at")
                .is_some()
        );
        assert_eq!(
            row.get::<Option<Uuid>, _>("file_deleted_by"),
            Some(admin_id)
        );
        assert_eq!(
            row.get::<Option<String>, _>("file_delete_reason")
                .as_deref(),
            Some("source_document_deleted")
        );
        assert_eq!(row.get::<Option<String>, _>("generated_manual_text"), None);
        assert_eq!(row.get::<Option<String>, _>("extracted_text"), None);
        let (status, _) = bytes_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}/download"),
            &admin_bearer,
        )
        .await;
        assert_ne!(
            status,
            StatusCode::OK,
            "translation {document_id} still downloads"
        );
    }

    // A translation that was signed keeps itself and its source.
    let (kept_source, kept_source_path) = upload_stored_pdf(
        &app,
        &admin_bearer,
        patient_id,
        "arztbrief",
        &format!("Arztbrief kept {tag}"),
        &pool,
    )
    .await;
    let (sent_translation, sent_translation_path) = upload_stored_pdf(
        &app,
        &admin_bearer,
        patient_id,
        "translated_document",
        &format!("Translation DE - kept {tag}"),
        &pool,
    )
    .await;
    sqlx::query("UPDATE documents SET signed_at = now(), signed_by = $2 WHERE id = $1")
        .bind(sent_translation)
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO document_translation_requests (
                document_id, patient_id, requested_language, requested_by, status,
                translated_text, translated_document_id
           ) VALUES ($1, $2, 'de', $3, 'completed', 'Befund', $4)"#,
    )
    .bind(kept_source)
    .bind(patient_id)
    .bind(admin_id)
    .bind(sent_translation)
    .execute(&pool)
    .await
    .unwrap();
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{kept_source}/delete"),
        &admin_bearer,
        Some(json!({ "reason": "Synthetic file uploaded to the wrong patient" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "document_translation_delivery_protected");
    assert!(kept_source_path.exists());
    assert!(sent_translation_path.exists());
    let keys: Vec<Option<String>> =
        sqlx::query_scalar("SELECT storage_key FROM documents WHERE id = ANY($1)")
            .bind(vec![kept_source, sent_translation])
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(keys.iter().all(Option::is_some), "{keys:?}");
}

#[tokio::test]
async fn sent_or_signed_document_file_cannot_be_deleted() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-delete-protected");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let recipient_id = seed_user(&pool, &tag, "patient_manager").await;

    for protection in ["sent", "signed"] {
        let (status, upload) = multipart_upload(
            &app,
            "/api/v1/documents/upload",
            &admin_bearer,
            &[
                ("patient_id", patient_id.to_string()),
                ("auto_name", format!("Protected {protection} {tag}")),
                ("art", "consent".to_string()),
                ("category", "compliance".to_string()),
                ("status", "active".to_string()),
                ("visibility", "internal".to_string()),
            ],
            &format!("protected-{protection}.pdf"),
            "application/pdf",
            b"%PDF-protected%",
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{upload}");
        let document_id = Uuid::parse_str(upload["id"].as_str().unwrap()).unwrap();

        if protection == "sent" {
            let (status, shared) = json_request(
                &app,
                "POST",
                &format!("/api/v1/documents/{document_id}/shares"),
                &admin_bearer,
                Some(json!({
                    "shared_with_user_id": recipient_id,
                    "channel": "email",
                    "requires_confirmation": true
                })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{shared}");
        } else {
            let (status, signed) = json_request(
                &app,
                "POST",
                &format!("/api/v1/documents/{document_id}/mark-signed"),
                &admin_bearer,
                Some(json!({ "compliance_kind": "dsgvo" })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{signed}");
        }

        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/documents/{document_id}/delete"),
            &admin_bearer,
            Some(json!({ "reason": "Must stay as evidence" })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "document_delivery_protected");
        assert_eq!(
            body["message"],
            "Sent or signed documents cannot be deleted"
        );

        let (status, detail) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}"),
            &admin_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["has_stored_file"], true);
        assert_eq!(detail["deletion_protected"], true);
    }
}

#[tokio::test]
async fn mark_document_signed_records_evidence_and_satisfies_compliance() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-sign");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    // Upload a consent document for the patient.
    let (status, upload) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("status", "active".to_string()),
            ("visibility", "internal".to_string()),
            ("auto_name", format!("DSGVO {tag}")),
            ("art", "consent".to_string()),
        ],
        &format!("dsgvo-{tag}.pdf"),
        "application/pdf",
        b"%PDF-consent%",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{upload}");
    let document_id = upload["id"].as_str().unwrap().to_string();

    // Record it as the signed DSGVO evidence.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/mark-signed"),
        &admin_bearer,
        Some(json!({ "compliance_kind": "dsgvo" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["compliance_updated"], true);
    assert_eq!(body["compliance_kind"], "dsgvo");

    // Signature evidence is recorded on the document.
    let doc_uuid = Uuid::parse_str(&document_id).unwrap();
    let (kind, signed_by): (Option<String>, Option<Uuid>) = sqlx::query_as(
        "SELECT compliance_kind, signed_by FROM documents WHERE id = $1 AND signed_at IS NOT NULL",
    )
    .bind(doc_uuid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kind.as_deref(), Some("dsgvo"));
    assert_eq!(signed_by, Some(admin_id));

    // The compliance flag was flipped atomically on the patient.
    let dsgvo_signed: Option<bool> = sqlx::query_scalar(
        "SELECT (legal_status->>'dsgvo_signed')::bool FROM patients WHERE id = $1",
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(dsgvo_signed, Some(true));

    // An unknown compliance kind is rejected.
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/mark-signed"),
        &admin_bearer,
        Some(json!({ "compliance_kind": "nonsense" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    sqlx::query("UPDATE documents SET status = 'archived' WHERE id = $1")
        .bind(doc_uuid)
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/mark-signed"),
        &admin_bearer,
        Some(json!({ "compliance_kind": "dsgvo" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    sqlx::query("UPDATE documents SET file_deleted_at = now() WHERE id = $1")
        .bind(doc_uuid)
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/mark-signed"),
        &admin_bearer,
        Some(json!({ "compliance_kind": "dsgvo" })),
    )
    .await;
    assert_eq!(status, StatusCode::GONE);
}

#[tokio::test]
async fn mark_signature_result_signed_uses_its_verified_source_document_type() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("signature-result-sign");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    let (status, source) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("status", "active".to_string()),
            ("visibility", "internal".to_string()),
            ("auto_name", format!("Schweigepflichtsentbindung {tag}")),
            ("art", "confidentiality_release".to_string()),
            ("category", "consent".to_string()),
        ],
        &format!("source-{tag}.pdf"),
        "application/pdf",
        b"%PDF-source%",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{source}");
    let source_id = Uuid::parse_str(source["id"].as_str().unwrap()).unwrap();

    let evidence_fields = [
        ("patient_id", patient_id.to_string()),
        ("status", "active".to_string()),
        ("visibility", "internal".to_string()),
        (
            "auto_name",
            format!("TEST - Schweigepflichtsentbindung {tag}"),
        ),
        ("art", "signature_evidence".to_string()),
        ("category", "consent".to_string()),
    ];
    let evidence_filename = format!("signed-{tag}.pdf");
    let (status, evidence) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &evidence_fields,
        &evidence_filename,
        "application/pdf",
        b"%PDF-signed%",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{evidence}");
    let evidence_id = Uuid::parse_str(evidence["id"].as_str().unwrap()).unwrap();
    let request_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO document_signature_requests (
               id, source_document_id, requested_by, source_sha256, source_context,
               signers, provider_account, test_mode, status, result_document_id,
               report_storage_key, report_sha256, signed_sha256
           ) VALUES ($1, $2, $3, $4, '{}'::jsonb, '[]'::jsonb, $5, true,
                     'completed', $6, $7, $8, $9)"#,
    )
    .bind(request_id)
    .bind(source_id)
    .bind(admin_id)
    .bind("a".repeat(64))
    .bind(format!("test-{tag}"))
    .bind(evidence_id)
    .bind(format!("report-{tag}.pdf"))
    .bind("b".repeat(64))
    .bind("c".repeat(64))
    .execute(&pool)
    .await
    .unwrap();

    // QA 2026-10-31: a TEST signature has no legal effect, and a signature in
    // review waits for its decision; neither becomes signed by one click.
    for (test_mode, request_status) in [(true, "completed"), (false, "needs_review")] {
        sqlx::query(
            "UPDATE document_signature_requests SET test_mode = $2, status = $3 WHERE id = $1",
        )
        .bind(request_id)
        .bind(test_mode)
        .bind(request_status)
        .execute(&pool)
        .await
        .unwrap();
        let (status, refused) = json_request(
            &app,
            "POST",
            &format!("/api/v1/documents/{evidence_id}/mark-signed"),
            &admin_bearer,
            Some(json!({ "compliance_kind": "confidentiality_release" })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    }
    let unsigned: bool =
        sqlx::query_scalar("SELECT signed_at IS NULL FROM documents WHERE id = $1")
            .bind(evidence_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(unsigned);

    sqlx::query(
        "UPDATE document_signature_requests SET test_mode = false, status = 'completed' WHERE id = $1",
    )
    .bind(request_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, signed) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{evidence_id}/mark-signed"),
        &admin_bearer,
        Some(json!({ "compliance_kind": "confidentiality_release" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    assert_eq!(signed["compliance_kind"], "confidentiality_release");

    let stored: (Option<String>, bool) = sqlx::query_as(
        "SELECT compliance_kind, signed_at IS NOT NULL FROM documents WHERE id = $1",
    )
    .bind(evidence_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored.0.as_deref(), Some("confidentiality_release"));
    assert!(stored.1);

    let unrelated_filename = format!("unrelated-{tag}.pdf");
    let (status, unrelated) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &evidence_fields,
        &unrelated_filename,
        "application/pdf",
        b"%PDF-unrelated%",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unrelated}");
    let unrelated_id = unrelated["id"].as_str().unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{unrelated_id}/mark-signed"),
        &admin_bearer,
        Some(json!({ "compliance_kind": "confidentiality_release" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}

/// QA 2026-10-31: one click confirms what a paper signature could record, no
/// more: the client's estimate needs proof, a replaced version and a document
/// out for signature are refused.
#[tokio::test]
async fn mark_signed_refuses_like_a_paper_signature() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("mark-signed-refusals");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    seed_quote_for_order(&pool, order_id, admin_id, &tag).await;
    let (status, estimate) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "order_cost_estimate", "patient_id": patient_id,
            "order_id": order_id, "language": "de"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{estimate}");
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/documents/{}/mark-signed",
            estimate["id"].as_str().unwrap()
        ),
        &admin_bearer,
        Some(json!({ "compliance_kind": "other" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "signature_evidence_required");

    let mut uploaded = Vec::new();
    for name in ["first", "second"] {
        let (status, upload) = multipart_upload(
            &app,
            "/api/v1/documents/upload",
            &admin_bearer,
            &[
                ("patient_id", patient_id.to_string()),
                ("status", "active".to_string()),
                ("visibility", "internal".to_string()),
                ("auto_name", format!("DSGVO {name} {tag}")),
                ("art", "consent".to_string()),
            ],
            &format!("{name}-{tag}.pdf"),
            "application/pdf",
            b"%PDF-consent%",
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{upload}");
        uploaded.push(Uuid::parse_str(upload["id"].as_str().unwrap()).unwrap());
    }
    let (first, second) = (uploaded[0], uploaded[1]);
    let mark = |id: Uuid| {
        let (app, bearer) = (&app, &admin_bearer);
        async move {
            json_request(
                app,
                "POST",
                &format!("/api/v1/documents/{id}/mark-signed"),
                bearer,
                Some(json!({ "compliance_kind": "dsgvo" })),
            )
            .await
        }
    };

    let request_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO document_signature_requests (
               id, source_document_id, requested_by, source_sha256, source_context,
               signers, provider_account, test_mode, status
           ) VALUES ($1, $2, $3, $4, '{}'::jsonb, '[]'::jsonb, $5, false, 'pending')"#,
    )
    .bind(request_id)
    .bind(first)
    .bind(admin_id)
    .bind("a".repeat(64))
    .bind(format!("test-{tag}"))
    .execute(&pool)
    .await
    .unwrap();
    let (status, refused) = mark(first).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "signature_already_pending");
    sqlx::query("UPDATE document_signature_requests SET status = 'withdrawn' WHERE id = $1")
        .bind(request_id)
        .execute(&pool)
        .await
        .unwrap();

    sqlx::query(
        r#"UPDATE documents
           SET version_root_document_id = $2, replaces_document_id = $2, version_number = 2
           WHERE id = $1"#,
    )
    .bind(second)
    .bind(first)
    .execute(&pool)
    .await
    .unwrap();
    let (status, refused) = mark(first).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "document_superseded");
    let (status, body) = mark(second).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// QA 2026-10-31: the framework contract document of an order without a
/// contract link is made for the patient's latest contract; signing it signs
/// that contract, not only the document.
#[tokio::test]
async fn a_signed_contract_document_signs_the_contract_of_an_unlinked_order() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("contract-unlinked-order");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    sqlx::query("UPDATE framework_contracts SET status = 'draft', signed_at = NULL WHERE id = $1")
        .bind(contract_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE orders SET contract_id = NULL WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, document) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "framework_contract", "patient_id": patient_id,
            "order_id": order_id, "language": "de"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{document}");
    let (status, signed) =
        support::paper_signature(&app, &admin_bearer, document["id"].as_str().unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    let contract_status: String =
        sqlx::query_scalar("SELECT status FROM framework_contracts WHERE id = $1")
            .bind(contract_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(contract_status, "signed");
}

#[tokio::test]
async fn lead_document_upload_and_signature_do_not_create_patient() {
    let Some((app, pool, admin_id, _admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("lead-document");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, created_by)
           VALUES ($1, $2, $3, $4)
           RETURNING id"#,
    )
    .bind(format!("First {tag}"))
    .bind(format!("Last {tag}"))
    .bind(format!("{tag}@example.com"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let patient_count_before: i64 = sqlx::query_scalar("SELECT count(*) FROM patients")
        .fetch_one(&pool)
        .await
        .unwrap();

    let file_bytes = b"%PDF-lead-consent%";
    let (upload_status, upload) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &pm_bearer,
        &[
            ("lead_id", lead_id.to_string()),
            ("status", "active".to_string()),
            ("visibility", "internal".to_string()),
            ("auto_name", format!("DSGVO {tag}")),
            ("art", "consent".to_string()),
            ("category", "compliance".to_string()),
        ],
        &format!("dsgvo-{tag}.pdf"),
        "application/pdf",
        file_bytes,
    )
    .await;
    assert_eq!(upload_status, StatusCode::OK, "upload body: {upload}");
    assert_eq!(upload["lead_id"], lead_id.to_string());
    assert!(upload["patient_id"].is_null());
    let document_id = Uuid::parse_str(upload["id"].as_str().unwrap()).unwrap();

    let (list_status, list) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?lead_id={lead_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(list_status, StatusCode::OK, "list body: {list}");
    let item = list
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == document_id.to_string())
        .expect("lead document in filtered list");
    assert_eq!(item["lead_id"], lead_id.to_string());
    assert!(item["patient_id"].is_null());
    assert!(item["lead_name"].as_str().unwrap().contains(&tag));

    let (download_status, downloaded) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &pm_bearer,
    )
    .await;
    assert_eq!(download_status, StatusCode::OK);
    assert_eq!(downloaded, file_bytes);

    let (signed_status, signed) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/mark-signed"),
        &pm_bearer,
        Some(json!({ "compliance_kind": "dsgvo" })),
    )
    .await;
    assert_eq!(signed_status, StatusCode::OK, "signed body: {signed}");
    assert_eq!(signed["lead_id"], lead_id.to_string());
    assert_eq!(signed["compliance_updated"], true);

    let compliance_status: String =
        sqlx::query_scalar("SELECT compliance_status FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(compliance_status, "signed");
    let patient_count_after: i64 = sqlx::query_scalar("SELECT count(*) FROM patients")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(patient_count_after, patient_count_before);
}

#[tokio::test]
async fn patient_manager_cannot_mark_unassigned_document_signed() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-sign-access");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, upload) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("status", "active".to_string()),
            ("visibility", "internal".to_string()),
            ("auto_name", format!("DSGVO {tag}")),
            ("art", "consent".to_string()),
        ],
        &format!("dsgvo-{tag}.pdf"),
        "application/pdf",
        b"%PDF-consent%",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{upload}");
    let document_id = upload["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/mark-signed"),
        &pm_bearer,
        Some(json!({ "compliance_kind": "dsgvo" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let doc_uuid = Uuid::parse_str(&document_id).unwrap();
    let signed_by: Option<Uuid> =
        sqlx::query_scalar("SELECT signed_by FROM documents WHERE id = $1")
            .bind(doc_uuid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(signed_by, None);

    let dsgvo_signed: Option<bool> = sqlx::query_scalar(
        "SELECT (legal_status->>'dsgvo_signed')::bool FROM patients WHERE id = $1",
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(dsgvo_signed, None);
}

/// `GET /documents/{id}/shares` needs `documents.shares.view` (CEO, patient
/// manager, interpreter team lead) plus the document's own row-level rule; an
/// interpreter who may open the document does not see its recipients. Creating
/// or revoking a share stays behind `documents.manage`.
#[tokio::test]
async fn document_share_trail_requires_shares_view_and_row_access() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-share-caps");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &format!("{tag}-med"), "medical").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &format!("{tag}-arztbrief"),
    )
    .await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    // A document filed on an appointment opens for that appointment's
    // interpreter only, not for every interpreter linked to the patient.
    sqlx::query("UPDATE appointments SET interpreter_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(interpreter_id)
        .execute(&pool)
        .await
        .unwrap();
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let teamlead_id = seed_user(&pool, &format!("{tag}-lead"), "teamlead_interpreter").await;
    seed_patient_assignment(&pool, patient_id, teamlead_id, admin_id).await;
    let teamlead_bearer = auth_header_for(teamlead_id, "teamlead_interpreter");
    let unassigned_id =
        seed_user(&pool, &format!("{tag}-other-lead"), "teamlead_interpreter").await;
    let unassigned_bearer = auth_header_for(unassigned_id, "teamlead_interpreter");
    // A medical document can only be shared with a colleague who may see it.
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_user_id": pm_id,
            "channel": "email",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let share_id = create_body["id"].as_str().unwrap().to_string();

    // The assigned interpreter can open the document but not its share trail.
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/shares"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // The assigned patient manager sees who received the document.
    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/shares"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list_body}");
    assert_eq!(list_body.as_array().unwrap().len(), 1);
    assert_eq!(list_body[0]["id"], share_id);
    // The team lead holds the capability, but the row-level rule keeps medical
    // documents closed to that role, so their trail stays closed too.
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/shares"),
        &teamlead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // On a document the team lead may open, the assigned team lead sees the trail.
    let general_document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        false,
        "sonstiges",
        &format!("{tag}-general"),
    )
    .await;
    let (status, general_share) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{general_document_id}/shares"),
        &admin_bearer,
        Some(json!({
            "shared_with_user_id": pm_id,
            "channel": "email",
            "requires_confirmation": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{general_share}");
    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{general_document_id}/shares"),
        &teamlead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list_body}");
    assert_eq!(list_body.as_array().unwrap().len(), 1);
    assert_eq!(list_body[0]["id"], general_share["id"]);
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{general_document_id}/shares"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // `documents.manage` is still required to share or revoke.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares"),
        &interpreter_bearer,
        Some(json!({
            "shared_with_provider_id": provider_id,
            "channel": "email",
            "message": "Interpreter mutation should stay blocked.",
            "requires_confirmation": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Insufficient permissions");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/shares/{share_id}/revoke"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The capability alone is not enough: an unassigned team lead is refused.
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{general_document_id}/shares"),
        &unassigned_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn machine_translation_draft_requires_configured_provider_and_open_request() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("doc-machine-draft");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &tag,
    )
    .await;

    // Without the internal translation service no draft can be produced.
    let (status, capability) = json_request(
        &app,
        "GET",
        "/api/v1/documents/translation-requests/machine-translation",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(capability["provider"], "local");
    assert_eq!(capability["status"], "not_configured");
    assert_eq!(capability["external_calls_enabled"], false);

    // German -> Russian requests are accepted alongside the existing German target.
    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &admin_bearer,
        Some(json!({
            "requested_language": "ru",
            "note": "Patient-facing Russian copy."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{create_body}");
    assert_eq!(create_body["requested_language"], "ru");
    let request_id = create_body["id"].as_str().unwrap().to_string();

    let (status, draft_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/machine-draft"),
        &admin_bearer,
        Some(json!({
            "source_text": "Diagnosen\nArterielle Hypertonie",
            "source_language": "de"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{draft_body}");
    assert_eq!(
        draft_body["message"],
        "Machine translation is not configured on this server"
    );

    let (status, update_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/update"),
        &admin_bearer,
        Some(json!({
            "status": "completed",
            "translated_text": "Диагнозы\nАртериальная гипертензия"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{update_body}");

    // Completed requests never produce a new machine draft.
    let (status, draft_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/machine-draft"),
        &admin_bearer,
        Some(json!({ "source_text": "Diagnosen", "source_language": "de" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{draft_body}");
}

#[tokio::test]
async fn document_translations_are_saved_as_children_with_a_translated_document() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("doc-translations");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    let document_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "released_internal",
        true,
        "arztbrief",
        &tag,
    )
    .await;

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/translations"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list_body}");
    assert_eq!(list_body.as_array().map(Vec::len), Some(0));

    // Without the internal translation service the preview is unavailable.
    let (status, preview_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translations/preview"),
        &admin_bearer,
        Some(json!({ "source_language": "de", "target_language": "ru" })),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{preview_body}");

    let (status, invalid_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translations"),
        &admin_bearer,
        Some(json!({
            "source_language": "de",
            "target_language": "de-ru",
            "translated_text": "Диагнозы",
            "provider": "manual"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{invalid_body}");

    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/translations"),
        &admin_bearer,
        Some(json!({
            "source_language": "de",
            "target_language": "ru",
            "source_text": "Diagnosen\nArterielle Hypertonie",
            "translated_text": "Диагнозы\nАртериальная гипертензия",
            "provider": "local"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["document_id"], document_id.to_string());
    assert_eq!(created["source_language"], "de");
    assert_eq!(created["target_language"], "ru");
    assert_eq!(created["provider"], "local");
    assert_eq!(created["characters"], 31);
    let translated_document_id =
        Uuid::parse_str(created["translated_document_id"].as_str().unwrap()).unwrap();

    let (status, translated_document) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{translated_document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{translated_document}");
    assert_eq!(translated_document["art"], "translated_document");
    assert_eq!(translated_document["category"], "translation");
    assert_eq!(translated_document["patient_id"], patient_id.to_string());
    assert_eq!(translated_document["document_language"], "ru");

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/translations"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list_body}");
    let items = list_body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], created["id"]);
    assert_eq!(
        items[0]["translated_document_id"],
        translated_document_id.to_string()
    );
}

/// Signature frames and cache fingerprints are validated separately; business
/// binding assertions compare the caller's values only.
fn bindings_without_generation_metadata(bindings: &Value) -> Value {
    let mut bindings = bindings.clone();
    if let Some(object) = bindings.as_object_mut() {
        object.remove("_signature_anchors");
        // Render metadata is validated independently; business bindings stay exact.
        object.remove("_contracting_party_fingerprint");
        // The quote an estimate was made for (release QA 2026-11-11).
        object.remove("_quote_number");
    }
    bindings
}

/// The medical flag and access category a document is stored with.
async fn stored_medical_classification(pool: &PgPool, document_id: Uuid) -> (bool, Option<String>) {
    let row = sqlx::query("SELECT is_medical, access_category FROM documents WHERE id = $1")
        .bind(document_id)
        .fetch_one(pool)
        .await
        .unwrap();
    (row.get("is_medical"), row.get("access_category"))
}

/// Audit rows of the enforced medical classification of a document
/// (acting user, previous values), oldest first.
async fn medical_classification_audits(
    pool: &PgPool,
    document_id: Uuid,
) -> Vec<(Option<Uuid>, Value)> {
    sqlx::query(
        r#"SELECT user_id, old_value
           FROM audit_log
           WHERE action = 'enforce_medical_document_classification'
             AND entity_type = 'document'
             AND entity_id = $1
           ORDER BY id"#,
    )
    .bind(document_id)
    .fetch_all(pool)
    .await
    .unwrap()
    .into_iter()
    .map(|row| (row.get("user_id"), row.get("old_value")))
    .collect()
}

async fn wait_for_medical_classification_audits(
    pool: &PgPool,
    document_id: Uuid,
) -> Vec<(Option<Uuid>, Value)> {
    support::wait_until("medical classification audit row", || async move {
        !medical_classification_audits(pool, document_id)
            .await
            .is_empty()
    })
    .await;
    medical_classification_audits(pool, document_id).await
}

async fn listed_document_ids(app: &axum::Router, bearer: &str, patient_id: Uuid) -> Vec<String> {
    let (status, body) = json_request(
        app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}"),
        bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body.as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["id"].as_str().map(str::to_string))
        .collect()
}

async fn document_detail_status(app: &axum::Router, bearer: &str, document_id: Uuid) -> StatusCode {
    json_request(
        app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        bearer,
        None,
    )
    .await
    .0
}

#[tokio::test]
async fn medical_category_or_type_makes_a_document_medical_on_every_write() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-medical-category");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let concierge_id = seed_user(&pool, &format!("{tag}-conc"), "concierge").await;
    let billing_id = seed_user(&pool, &format!("{tag}-bill"), "billing").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    // Upload: a doctor letter ("Medical / Doctor letter") sent as non-medical
    // is stored as medical data with the medical access category.
    let (status, uploaded) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("auto_name", format!("Arztbrief {tag}")),
            ("art", "arztbrief".to_string()),
            ("category", "medical_arztbrief".to_string()),
            ("is_medical", "false".to_string()),
            ("access_category", "internal".to_string()),
            ("status", "active".to_string()),
            ("visibility", "released_internal".to_string()),
        ],
        &format!("arztbrief-{tag}.pdf"),
        "application/pdf",
        b"%PDF-arztbrief%",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{uploaded}");
    assert_eq!(uploaded["is_medical"], true);
    let letter_id = Uuid::parse_str(uploaded["id"].as_str().unwrap()).unwrap();
    assert_eq!(
        stored_medical_classification(&pool, letter_id).await,
        (true, Some("medical".to_string()))
    );
    let audits = wait_for_medical_classification_audits(&pool, letter_id).await;
    assert_eq!(audits.len(), 1, "{audits:?}");
    assert_eq!(audits[0].0, Some(admin_id));
    assert_eq!(
        audits[0].1,
        json!({ "is_medical": false, "access_category": "internal" })
    );

    // A clinic letter is not medical: it stays as sent and assigned roles see it.
    let upload_administrative = |name: &'static str| {
        let app = app.clone();
        let bearer = admin_bearer.clone();
        let tag = tag.clone();
        async move {
            let (status, uploaded) = multipart_upload(
                &app,
                "/api/v1/documents/upload",
                &bearer,
                &[
                    ("patient_id", patient_id.to_string()),
                    ("auto_name", format!("{name} {tag}")),
                    ("art", "clinic_letter".to_string()),
                    ("category", "administrative".to_string()),
                    ("is_medical", "false".to_string()),
                    ("status", "active".to_string()),
                    ("visibility", "released_internal".to_string()),
                ],
                &format!("{name}-{tag}.pdf"),
                "application/pdf",
                b"%PDF-clinic-letter%",
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{uploaded}");
            Uuid::parse_str(uploaded["id"].as_str().unwrap()).unwrap()
        }
    };
    let findings_id = upload_administrative("findings").await;
    let lab_id = upload_administrative("lab").await;
    assert!(!stored_medical_classification(&pool, findings_id).await.0);
    assert_eq!(
        document_detail_status(&app, &concierge_bearer, findings_id).await,
        StatusCode::OK
    );
    assert_eq!(
        document_detail_status(&app, &billing_bearer, findings_id).await,
        StatusCode::OK
    );
    assert!(
        medical_classification_audits(&pool, findings_id)
            .await
            .is_empty()
    );

    // Update: refiled under a medical category, or given a medical document
    // type, the document becomes medical whatever the flag in the request.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{findings_id}/update"),
        &admin_bearer,
        Some(json!({
            "category": "medical_befund",
            "is_medical": false,
            "access_category": "patient"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{lab_id}/update"),
        &admin_bearer,
        Some(json!({ "art": "lab_analysis" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for (document_id, previous_access) in [(findings_id, "patient"), (lab_id, "internal")] {
        assert_eq!(
            stored_medical_classification(&pool, document_id).await,
            (true, Some("medical".to_string()))
        );
        let audits = wait_for_medical_classification_audits(&pool, document_id).await;
        assert_eq!(audits.len(), 1, "{audits:?}");
        assert_eq!(
            audits[0].1,
            json!({ "is_medical": false, "access_category": previous_access })
        );
    }

    // Concierge and billing no longer list, open or download them.
    for bearer in [&concierge_bearer, &billing_bearer] {
        let listed = listed_document_ids(&app, bearer, patient_id).await;
        for document_id in [letter_id, findings_id, lab_id] {
            assert!(!listed.contains(&document_id.to_string()), "{listed:?}");
            assert_eq!(
                document_detail_status(&app, bearer, document_id).await,
                StatusCode::FORBIDDEN
            );
        }
        let (status, _) = bytes_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{letter_id}/download"),
            bearer,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    // The interpreter sees only documents opened to him (owner decision
    // 2026-09-28): the patient link alone does not open the released letter,
    // a share to him does, and the medical release rule keeps working.
    let listed = listed_document_ids(&app, &interpreter_bearer, patient_id).await;
    assert!(!listed.contains(&letter_id.to_string()), "{listed:?}");
    share_document_with_user(&pool, letter_id, interpreter_id, admin_id).await;
    let listed = listed_document_ids(&app, &interpreter_bearer, patient_id).await;
    assert!(listed.contains(&letter_id.to_string()), "{listed:?}");
    assert_eq!(
        document_detail_status(&app, &interpreter_bearer, letter_id).await,
        StatusCode::OK
    );
}

/// A share of the document to a staff user, as the share dialog records it.
async fn share_document_with_user(pool: &PgPool, document_id: Uuid, user_id: Uuid, by: Uuid) {
    sqlx::query(
        r#"INSERT INTO document_shares (document_id, shared_with_user_id, shared_by, channel)
           VALUES ($1, $2, $3, 'portal')"#,
    )
    .bind(document_id)
    .bind(user_id)
    .bind(by)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn intake_review_under_a_medical_category_makes_the_document_medical() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-medical-intake");
    let (status, uploaded) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[("manual_intake", "true".to_string())],
        &format!("scan-{tag}.pdf"),
        "application/pdf",
        b"%PDF-intake-scan%",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{uploaded}");
    let document_id = Uuid::parse_str(uploaded["id"].as_str().unwrap()).unwrap();
    assert!(!stored_medical_classification(&pool, document_id).await.0);

    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &admin_bearer,
        Some(json!({
            "patient_id": patient_id,
            "art": "arztbrief",
            "category": "medical_arztbrief",
            "status": "active"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_medical_classification(&pool, document_id).await,
        (true, Some("medical".to_string()))
    );
    let audits = wait_for_medical_classification_audits(&pool, document_id).await;
    assert_eq!(audits.len(), 1, "{audits:?}");
    assert_eq!(audits[0].0, Some(admin_id));
}

/// The repair of the migration, re-run on synthetic documents.
const MEDICAL_CLASSIFICATION_REPAIR: &str =
    include_str!("../../../migrations/20260928110000_enforce_medical_document_classification.sql");

#[allow(clippy::too_many_arguments)]
async fn seed_classified_document(
    pool: &PgPool,
    uploaded_by: Uuid,
    patient_id: Uuid,
    category: &str,
    art: &str,
    is_medical: bool,
    access_category: &str,
    visibility: &str,
) -> Uuid {
    let document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, auto_name, original_filename, art, category, status,
                visibility, is_medical, access_category, mime_type, file_size,
                version_root_document_id, version_number, uploaded_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6, 'active',
                $7, $8, $9, 'application/pdf', 1234,
                $1, 1, $10
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(format!("Synthetic {art} {document_id}"))
    .bind(format!("{document_id}.pdf"))
    .bind(art)
    .bind(category)
    .bind(visibility)
    .bind(is_medical)
    .bind(access_category)
    .bind(uploaded_by)
    .execute(pool)
    .await
    .unwrap();
    document_id
}

#[tokio::test]
async fn medical_classification_repair_closes_non_medical_exposure_and_keeps_releases() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-medical-repair");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let concierge_id = seed_user(&pool, &format!("{tag}-conc"), "concierge").await;
    let billing_id = seed_user(&pool, &format!("{tag}-bill"), "billing").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;
    let patient_user_id = seed_user(&pool, &format!("{tag}-pat"), "patient").await;
    for user_id in [concierge_id, interpreter_id, patient_user_id] {
        seed_patient_assignment(&pool, patient_id, user_id, admin_id).await;
    }
    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let billing_bearer = auth_header_for(billing_id, "billing");

    // Filed before the server enforced the classification.
    let letter_id = seed_classified_document(
        &pool,
        admin_id,
        patient_id,
        "medical_arztbrief",
        "arztbrief",
        false,
        "internal",
        "released_internal",
    )
    .await;
    let portal_plan_id = seed_classified_document(
        &pool,
        admin_id,
        patient_id,
        "general",
        "treatment_plan",
        false,
        "patient",
        "patient_visible",
    )
    .await;
    // Released to the patient portal.
    sqlx::query(
        r#"INSERT INTO document_shares (document_id, shared_with_user_id, shared_by, channel)
           VALUES ($1, $2, $3, 'patient_portal')"#,
    )
    .bind(portal_plan_id)
    .bind(patient_user_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    // Not medical, and already medical: both stay as they are.
    let clinic_letter_id = seed_classified_document(
        &pool,
        admin_id,
        patient_id,
        "administrative",
        "clinic_letter",
        false,
        "internal",
        "released_internal",
    )
    .await;
    let findings_id = seed_classified_document(
        &pool,
        admin_id,
        patient_id,
        "medical_befund",
        "befund",
        true,
        "medical",
        "released_internal",
    )
    .await;

    // The exposure: concierge and billing open the doctor letter.
    assert_eq!(
        document_detail_status(&app, &concierge_bearer, letter_id).await,
        StatusCode::OK
    );
    assert_eq!(
        document_detail_status(&app, &billing_bearer, letter_id).await,
        StatusCode::OK
    );

    sqlx::raw_sql(MEDICAL_CLASSIFICATION_REPAIR)
        .execute(&pool)
        .await
        .unwrap();

    for (document_id, visibility, previous_access) in [
        (letter_id, "released_internal", "internal"),
        (portal_plan_id, "patient_visible", "patient"),
    ] {
        assert_eq!(
            stored_medical_classification(&pool, document_id).await,
            (true, Some("medical".to_string()))
        );
        let stored_visibility: String =
            sqlx::query_scalar("SELECT visibility FROM documents WHERE id = $1")
                .bind(document_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored_visibility, visibility);
        let audits = medical_classification_audits(&pool, document_id).await;
        assert_eq!(audits.len(), 1, "{audits:?}");
        // The migration, not a person, made the change.
        assert_eq!(audits[0].0, None);
        assert_eq!(
            audits[0].1,
            json!({ "is_medical": false, "access_category": previous_access })
        );
    }
    assert_eq!(
        stored_medical_classification(&pool, clinic_letter_id).await,
        (false, Some("internal".to_string()))
    );
    assert!(
        medical_classification_audits(&pool, clinic_letter_id)
            .await
            .is_empty()
    );
    assert!(
        medical_classification_audits(&pool, findings_id)
            .await
            .is_empty()
    );

    // Re-running changes and audits nothing more.
    sqlx::raw_sql(MEDICAL_CLASSIFICATION_REPAIR)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        medical_classification_audits(&pool, letter_id).await.len(),
        1
    );

    // Only the non-medical exposure goes away.
    for bearer in [&concierge_bearer, &billing_bearer] {
        let listed = listed_document_ids(&app, bearer, patient_id).await;
        assert!(!listed.contains(&letter_id.to_string()), "{listed:?}");
        assert!(!listed.contains(&portal_plan_id.to_string()), "{listed:?}");
        assert_eq!(
            document_detail_status(&app, bearer, letter_id).await,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        document_detail_status(&app, &concierge_bearer, clinic_letter_id).await,
        StatusCode::OK
    );
    // The release to the patient and to the interpreter it is shared to keep
    // working (an interpreter sees only documents opened to him).
    share_document_with_user(&pool, letter_id, interpreter_id, admin_id).await;
    assert_eq!(
        document_detail_status(
            &app,
            &auth_header_for(interpreter_id, "interpreter"),
            letter_id
        )
        .await,
        StatusCode::OK
    );
    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/me/documents",
        &auth_header_for(patient_user_id, "patient"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == portal_plan_id.to_string() && item["is_medical"] == true),
        "{body}"
    );
}

/// Order documents take the payer of the same order (with its full address)
/// and never the payer of another order of the patient.
#[tokio::test]
async fn order_documents_name_the_payer_of_the_same_order_with_address() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-payer");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(
        &pool,
        patient_id,
        contract_id,
        admin_id,
        &format!("{tag}-a"),
    )
    .await;
    let other_order = seed_order_with_contract(
        &pool,
        patient_id,
        contract_id,
        admin_id,
        &format!("{tag}-b"),
    )
    .await;
    // A payer on another order of the same patient must not leak.
    sqlx::query("UPDATE orders SET payer_contact_name = 'Fremder Zahler' WHERE id = $1")
        .bind(other_order)
        .execute(&pool)
        .await
        .unwrap();

    let generate = |order: Uuid| {
        json!({
            "template_id": "cost_coverage_declaration",
            "patient_id": patient_id,
            "order_id": order,
            "language": "de",
            "bindings": {},
        })
    };
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(order_id)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let document_id = body["id"].as_str().unwrap().to_string();
    let (_, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    let text = extract_pdf_text(&bytes);
    assert!(!text.contains("Fremder Zahler"), "{text}");

    sqlx::query(
        r#"UPDATE orders SET payer_contact_name = 'Justus Geldgeber',
               payer_address_street = 'Zahlerweg 7', payer_address_zip = '50667',
               payer_address_city = 'Köln', payer_address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(order_id)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let document_id = body["id"].as_str().unwrap().to_string();
    let (_, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    let text = extract_pdf_text(&bytes);
    assert!(text.contains("Justus Geldgeber"), "{text}");
    assert!(text.contains("Zahlerweg 7"), "{text}");
    assert!(!text.contains("Fremder Zahler"), "{text}");
}

/// A minor's single order names both parents as the contracting party in
/// their own name for the child and gives each a signature frame.
#[tokio::test]
async fn minor_single_order_names_both_parents_and_their_signature_frames() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-minor");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query("UPDATE patients SET birth_date = '2016-03-04' WHERE id = $1")
        .bind(patient_id)
        .execute(&pool)
        .await
        .unwrap();
    for name in ["Erika Muster", "Max Muster"] {
        sqlx::query(
            r#"INSERT INTO patient_relations (patient_id, related_name, relation_type,
                                              address_street, address_zip, address_city)
               VALUES ($1, $2, 'parent', 'Nebenweg 2', '80331', 'München')"#,
        )
        .bind(patient_id)
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
    }
    let contract_id = seed_framework_contract(&pool, patient_id, admin_id, &tag).await;
    let order_id = seed_order_with_contract(&pool, patient_id, contract_id, admin_id, &tag).await;
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "single_order",
            "patient_id": patient_id,
            "order_id": order_id,
            "language": "de",
            "bindings": {},
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let document_id = body["id"].as_str().unwrap().to_string();
    let (_, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    let roles = detail["generated_bindings"]["_signature_anchors"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|anchor| anchor["role"].as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        roles,
        vec!["guardian_1", "agency", "guardian_2"],
        "{detail}"
    );
    let (_, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    let text = extract_pdf_text(&bytes);
    assert!(text.contains("Erika Muster"), "{text}");
    assert!(text.contains("Max Muster"), "{text}");
    assert!(text.contains("zugunsten des Patienten"), "{text}");
}

/// A minor lead under joint custody with `contacts` as its parents, each with
/// a legal-representative row and identity proofs; `converted_patient_id`
/// marks the lead as converted into that patient.
async fn seed_joint_custody_lead(
    pool: &PgPool,
    admin: Uuid,
    tag: &str,
    contacts: &[Value],
    converted_patient_id: Option<Uuid>,
) -> Uuid {
    let lead: Uuid = sqlx::query_scalar(
        "INSERT INTO leads(first_name,last_name,date_of_birth,email,legal_sex,street_address,zip_code,city,country,citizenships,trusted_contacts,portal_submitted_at,created_by,converted_patient_id) VALUES('Mia',$1,'2015-06-07',$2,'female','Kinderweg 11','10115','Berlin','DE','{DE}',$3,now(),$4,$5) RETURNING id",
    )
    .bind(format!("Kind-{tag}"))
    .bind(format!("child-{tag}@example.test"))
    .bind(json!(contacts))
    .bind(admin)
    .bind(converted_patient_id)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO lead_gwg_declarations(lead_id,custody) VALUES($1,'joint')")
        .bind(lead)
        .execute(pool)
        .await
        .unwrap();
    for (index, contact) in contacts.iter().enumerate() {
        let id: Uuid = contact["id"].as_str().unwrap().parse().unwrap();
        let (first, last) = contact["name"].as_str().unwrap().split_once(' ').unwrap();
        sqlx::query(
            "INSERT INTO lead_representatives(lead_id,contact_id,role,contact_origin,first_name,last_name,citizenships,street,zip,city,country,id_document_type,id_document_number,id_issuing_authority,id_issuing_country,id_issued_on,id_valid_until,country_questions) VALUES($1,$2,'legal_representative','staff',$3,$4,'{DE}',$5,'80331','München','DE','passport',$6,'Stadt München','DE','2020-01-02','2035-01-02',jsonb_build_object('pep_self',false,'pep_related',false,'sanctions_links',false))",
        )
        .bind(lead)
        .bind(id)
        .bind(first)
        .bind(last)
        .bind(format!("Elternweg {}", index + 21))
        .bind(format!("QA-{tag}-{index}"))
        .execute(pool)
        .await
        .unwrap();
        for kind in ["representative_identity", "representative_authority"] {
            let document = Uuid::new_v4();
            sqlx::query("INSERT INTO documents(id,lead_id,auto_name,original_filename,art,category,status,visibility,is_medical,mime_type,version_root_document_id,version_number,uploaded_by) VALUES($1,$2,'Synthetic proof','proof.pdf',$3,'identity','active','internal',false,'application/pdf',$1,1,$4)")
                .bind(document).bind(lead).bind(kind).bind(admin).execute(pool).await.unwrap();
            sqlx::query("INSERT INTO lead_portal_uploads(document_id,lead_id,uploaded_by,access_kind,kind,representative_id) VALUES($1,$2,$3,'guardian',$4,$5)")
                .bind(document).bind(lead).bind(admin).bind(kind).bind(id).execute(pool).await.unwrap();
        }
    }
    lead
}

/// Step 3 of the cabinet as the lead answered it: the parent `contact` is the
/// invoice recipient, who pays (`pays`) or not (`lead_invoice_recipients`,
/// the one source of the recipient).
async fn set_parent_invoice_recipient(pool: &PgPool, lead: Uuid, contact: &Value, pays: bool) {
    let id: Uuid = contact["id"].as_str().unwrap().parse().unwrap();
    let (first, last) = contact["name"].as_str().unwrap().split_once(' ').unwrap();
    sqlx::query(
        r#"INSERT INTO lead_invoice_recipients(lead_id,recipient,recipient_is_payer,representative_contact_id,recipient_type,first_name,last_name,email)
           VALUES($1,'self',$2,$3,'person',$4,$5,$6)
           ON CONFLICT (lead_id) DO UPDATE
           SET recipient_is_payer = EXCLUDED.recipient_is_payer,
               representative_contact_id = EXCLUDED.representative_contact_id"#,
    )
    .bind(lead)
    .bind(pays)
    .bind(id)
    .bind(first)
    .bind(last)
    .bind(contact["email"].as_str())
    .execute(pool)
    .await
    .unwrap();
}

/// Generates a contract document and returns the PDF text with the roles of
/// its signature frames.
async fn generate_contract_text(
    app: &axum::Router,
    bearer: &str,
    payload: Value,
) -> (String, Vec<String>) {
    let (status, body) = json_request(
        app,
        "POST",
        "/api/v1/documents/generate",
        bearer,
        Some(payload),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = body["id"].as_str().unwrap().to_string();
    let (_, detail) =
        json_request(app, "GET", &format!("/api/v1/documents/{id}"), bearer, None).await;
    let roles = detail["generated_bindings"]["_signature_anchors"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|anchor| anchor["role"].as_str().map(str::to_string))
        .collect();
    let (status, bytes) = bytes_request(
        app,
        "GET",
        &format!("/api/v1/documents/{id}/download"),
        bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    (extract_pdf_text(&bytes), roles)
}

fn joint_custody_parents(tag: &str) -> Vec<Value> {
    vec![
        json!({
            "id": Uuid::new_v4(), "name": "Anna Mutter", "relation": "mother",
            "birth_date": "1985-03-02", "email": format!("anna-{tag}@example.test"),
            "phone": "+49 30 1234567"
        }),
        json!({
            "id": Uuid::new_v4(), "name": "Boris Vater", "relation": "father",
            "birth_date": "1984-01-09", "email": format!("boris-{tag}@example.test"),
            "phone": "+49 30 7654321"
        }),
    ]
}

/// The parent the cabinet named as invoice recipient who also pays contracts
/// alone (owner decision 2026-10-25, map item 94): the Rahmenvertrag and the
/// Einzelauftrag of a minor lead name that parent as the only Auftraggeber —
/// no Gesamtschuldner sentence, one guardian frame — while the other custody
/// parent is no party. Once that parent no longer pays the invoice it
/// receives, the parent with access to the form is the one party (owner
/// 2026-11-18).
#[tokio::test]
async fn minor_lead_contract_names_only_the_parent_who_receives_and_pays_the_invoice() {
    let Some((app, pool, admin, bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("lead-paying-parent");
    let parents = joint_custody_parents(&tag);
    let lead = seed_joint_custody_lead(&pool, admin, &tag, &parents, None).await;
    let mother: Uuid = parents[0]["id"].as_str().unwrap().parse().unwrap();
    sqlx::query(
        "INSERT INTO lead_payer_declarations(lead_id,payer_kind,payer_representative_id,source_of_funds,payer_informed_at,acts_on_own_account,own_account_answered,payment_method,account_country,account_holder,bank_name,via_third_party) VALUES($1,'representative',$2,'employment',now(),true,true,'bank_transfer','DE','Anna Mutter','Musterbank',false)",
    )
    .bind(lead)
    .bind(mother)
    .execute(&pool)
    .await
    .unwrap();
    set_parent_invoice_recipient(&pool, lead, &parents[0], true).await;
    let contract: Uuid = sqlx::query_scalar("INSERT INTO framework_contracts(lead_id,contract_number,status,created_by) VALUES($1,$2,'draft',$3) RETURNING id")
        .bind(lead).bind(format!("FC-{tag}")).bind(admin).fetch_one(&pool).await.unwrap();
    let order: Uuid = sqlx::query_scalar("INSERT INTO orders(source_lead_id,contract_id,order_number,created_by) VALUES($1,$2,$3,$4) RETURNING id")
        .bind(lead).bind(contract).bind(format!("AUF-{tag}")).bind(admin).fetch_one(&pool).await.unwrap();
    seed_quote_for_order(&pool, order, admin, &tag).await;

    for template in ["framework_contract", "single_order"] {
        let (text, roles) = generate_contract_text(
            &app,
            &bearer,
            json!({"template_id":template,"lead_id":lead,"order_id":order,"language":"de"}),
        )
        .await;
        assert!(text.contains("Anna Mutter"), "{template}: {text}");
        assert!(text.contains("Elternweg 21"), "{template}: {text}");
        assert!(!text.contains("Boris Vater"), "{template}: {text}");
        assert!(!text.contains("Elternweg 22"), "{template}: {text}");
        assert!(
            !text.contains("Mehrere Auftraggeber haften als Gesamtschuldner"),
            "{template}: {text}"
        );
        assert!(
            !text.contains("gemeinsam „Auftraggeber“ genannt"),
            "{template}: {text}"
        );
        assert!(
            text.contains("zugunsten des Patienten") || text.contains("zugunsten der Patientin"),
            "{template}: {text}"
        );
        assert_eq!(roles, vec!["guardian_1", "agency"], "{template}");
    }

    // The mother receives the invoice but someone else pays: no paying
    // parent, so the parent with access to the form contracts alone (owner
    // 2026-11-18) — without a login the first parent with an e-mail address.
    set_parent_invoice_recipient(&pool, lead, &parents[0], false).await;
    let (text, roles) = generate_contract_text(
        &app,
        &bearer,
        json!({"template_id":"framework_contract","lead_id":lead,"order_id":order,"language":"de"}),
    )
    .await;
    assert!(text.contains("Anna Mutter"), "{text}");
    assert!(!text.contains("Boris Vater"), "{text}");
    assert!(
        !text.contains("Mehrere Auftraggeber haften als Gesamtschuldner"),
        "{text}"
    );
    // § 1: the child is treated, not the parent (owner 2026-11-03).
    assert!(
        text.contains("Der Auftraggeber beabsichtigt, das Kind"),
        "{text}"
    );
    assert_eq!(roles, vec!["guardian_1", "agency"]);
}

/// QA 2026-11-01, W2 N1: the paying parent changed after signature. The order
/// named the new parent, the signed Rahmenvertrag the old one, nothing blocked,
/// and the invoice went to the old parent.
#[tokio::test]
async fn a_change_of_the_paying_parent_outdates_the_signed_framework_contract() {
    let Some((app, pool, admin, bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("paying-parent-change");
    let parents = joint_custody_parents(&tag);
    let lead = seed_joint_custody_lead(&pool, admin, &tag, &parents, None).await;
    let mother: Uuid = parents[0]["id"].as_str().unwrap().parse().unwrap();
    let father: Uuid = parents[1]["id"].as_str().unwrap().parse().unwrap();
    sqlx::query(
        "INSERT INTO lead_payer_declarations(lead_id,payer_kind,payer_representative_id,source_of_funds,acts_on_own_account,own_account_answered) VALUES($1,'representative',$2,'employment',true,true)",
    )
    .bind(lead)
    .bind(mother)
    .execute(&pool)
    .await
    .unwrap();
    set_parent_invoice_recipient(&pool, lead, &parents[0], true).await;
    let contract: Uuid = sqlx::query_scalar("INSERT INTO framework_contracts(lead_id,contract_number,status,created_by) VALUES($1,$2,'draft',$3) RETURNING id")
        .bind(lead).bind(format!("FC-{tag}")).bind(admin).fetch_one(&pool).await.unwrap();
    let order: Uuid = sqlx::query_scalar("INSERT INTO orders(source_lead_id,contract_id,order_number,created_by) VALUES($1,$2,$3,$4) RETURNING id")
        .bind(lead).bind(contract).bind(format!("AUF-{tag}")).bind(admin).fetch_one(&pool).await.unwrap();
    seed_quote_for_order(&pool, order, admin, &tag).await;
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &bearer,
        Some(json!({"template_id":"framework_contract","lead_id":lead,"order_id":order,"language":"de"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let old_version: Uuid = generated["id"].as_str().unwrap().parse().unwrap();
    // QA 2026-11-01, V2: the Kostenvoranschlag prints the Auftraggeber too.
    let estimate_request = json!({"template_id":"order_cost_estimate","lead_id":lead,"order_id":order,"language":"de"});
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &bearer,
        Some(estimate_request.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let old_estimate: Uuid = generated["id"].as_str().unwrap().parse().unwrap();
    sqlx::query(
        "UPDATE framework_contracts SET status = 'signed', signed_at = now() WHERE id = $1",
    )
    .bind(contract)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE orders SET signed_patient = true, signed_patient_at = now() WHERE id = $1")
        .bind(order)
        .execute(&pool)
        .await
        .unwrap();
    let path = format!("/api/v1/leads/{lead}/payer-declaration");
    let current = |document: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Option<bool>>("SELECT document_terms_current($1)")
                .bind(document)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert_eq!(current(old_version).await, None);
    assert_eq!(current(old_estimate).await, Some(true));

    // The same parent again changes nothing.
    let same = json!({ "payer_kind": "representative", "payer_representative_id": mother, "acts_on_own_account": true });
    let (status, body) = json_request(&app, "POST", &path, &bearer, Some(same)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(current(old_estimate).await, Some(true));
    let unchanged: String =
        sqlx::query_scalar("SELECT status FROM framework_contracts WHERE id = $1")
            .bind(contract)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(unchanged, "signed");

    let other = json!({ "payer_kind": "representative", "payer_representative_id": father, "acts_on_own_account": true });
    let (status, body) = json_request(&app, "POST", &path, &bearer, Some(other)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status_after, signed_at): (String, Option<chrono::DateTime<chrono::Utc>>) =
        sqlx::query_as("SELECT status, signed_at FROM framework_contracts WHERE id = $1")
            .bind(contract)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status_after, "draft");
    assert_eq!(signed_at, None);
    assert_eq!(current(old_version).await, Some(false));
    assert_eq!(current(old_estimate).await, Some(false));
    let signed_patient: bool =
        sqlx::query_scalar("SELECT signed_patient FROM orders WHERE id = $1")
            .bind(order)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        !signed_patient,
        "the signed order names the previous parent"
    );
    let (_, lead_body) =
        json_request(&app, "GET", &format!("/api/v1/leads/{lead}"), &bearer, None).await;
    let estimate_check = lead_body["readiness"]["checks"]
        .as_array()
        .and_then(|checks| {
            checks
                .iter()
                .find(|check| check["key"] == "order_cost_estimate_document_generated")
        })
        .unwrap_or_else(|| panic!("no estimate check: {lead_body}"));
    assert_eq!(estimate_check["passed"], false, "{lead_body}");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log
         WHERE action = 'update_framework_contract_status' AND entity_id = $1
           AND context ->> 'reason' = 'contracting_parent_changed'",
    )
    .bind(contract)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    // The invoice follows: "the recipient is the payer" names the father now.
    let (recipient, pays): (Option<Uuid>, Option<bool>) = sqlx::query_as(
        "SELECT representative_contact_id, recipient_is_payer FROM lead_invoice_recipients WHERE lead_id = $1",
    )
    .bind(lead)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((recipient, pays), (Some(father), Some(true)));

    // The signed old version proves nothing for a manual "signed".
    sqlx::query("UPDATE documents SET signed_at = now() WHERE id = $1")
        .bind(old_version)
        .execute(&pool)
        .await
        .unwrap();
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract}/status"),
        &bearer,
        Some(json!({ "status": "signed" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");

    // The new version names the father alone and is current.
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &bearer,
        Some(json!({"template_id":"framework_contract","lead_id":lead,"order_id":order,"language":"de"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let new_version: Uuid = generated["id"].as_str().unwrap().parse().unwrap();
    assert_ne!(new_version, old_version);
    assert_eq!(current(new_version).await, Some(true));
    let (_, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{new_version}/download"),
        &bearer,
    )
    .await;
    let text = extract_pdf_text(&bytes);
    assert!(text.contains("Boris Vater"), "{text}");
    assert!(!text.contains("Anna Mutter"), "{text}");

    // So does the new estimate.
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &bearer,
        Some(estimate_request),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let new_estimate: Uuid = generated["id"].as_str().unwrap().parse().unwrap();
    assert_ne!(new_estimate, old_estimate);
    assert_eq!(current(new_estimate).await, Some(true));
    let (_, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{new_estimate}/download"),
        &bearer,
    )
    .await;
    let text = extract_pdf_text(&bytes);
    assert!(text.contains("Boris Vater"), "{text}");
    assert!(!text.contains("Anna Mutter"), "{text}");
}

/// The same rule for the documents of a converted patient: the answer of the
/// lead that became the patient applies, the parent matched to the patient
/// relation its entry made (`source_contact_id`).
#[tokio::test]
async fn converted_minor_contract_names_only_the_parent_who_receives_and_pays_the_invoice() {
    let Some((app, pool, admin, bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("patient-paying-parent");
    let patient = seed_patient(&pool, admin, &tag).await;
    sqlx::query(
        "UPDATE patients SET first_name='Mia',last_name=$2,birth_date='2015-06-07' WHERE id=$1",
    )
    .bind(patient)
    .bind(format!("Kind-{tag}"))
    .execute(&pool)
    .await
    .unwrap();
    let parents = joint_custody_parents(&tag);
    let lead = seed_joint_custody_lead(&pool, admin, &tag, &parents, Some(patient)).await;
    set_parent_invoice_recipient(&pool, lead, &parents[0], true).await;
    for (index, parent) in parents.iter().enumerate() {
        let contact: Uuid = parent["id"].as_str().unwrap().parse().unwrap();
        sqlx::query(
            r#"INSERT INTO patient_relations (patient_id, related_name, relation_type, source_contact_id,
                                              birth_date, address_street, address_zip, address_city)
               VALUES ($1, $2, 'parent', $3, $4::date, $5, '80331', 'München')"#,
        )
        .bind(patient)
        .bind(parent["name"].as_str())
        .bind(contact)
        .bind(parent["birth_date"].as_str())
        .bind(format!("Elternweg {}", index + 21))
        .execute(&pool)
        .await
        .unwrap();
    }
    let contract = seed_framework_contract(&pool, patient, admin, &tag).await;
    let order = seed_order_with_contract(&pool, patient, contract, admin, &tag).await;

    let (text, roles) = generate_contract_text(
        &app,
        &bearer,
        json!({"template_id":"framework_contract","patient_id":patient,"order_id":order,"language":"de"}),
    )
    .await;
    assert!(text.contains("Anna Mutter"), "{text}");
    assert!(text.contains("geb. am 02.03.1985"), "{text}");
    assert!(!text.contains("Boris Vater"), "{text}");
    assert!(
        !text.contains("Mehrere Auftraggeber haften als Gesamtschuldner"),
        "{text}"
    );
    assert_eq!(roles, vec!["guardian_1", "agency"]);
    // QA 2026-10-25, R-5: the card's "Vertragspartei" names the same
    // party as the signed contract.
    assert_eq!(
        payer_summary_party_names(&app, &bearer, patient).await,
        vec!["Anna Mutter".to_string()]
    );

    set_parent_invoice_recipient(&pool, lead, &parents[0], false).await;
    let (text, roles) = generate_contract_text(
        &app,
        &bearer,
        json!({"template_id":"framework_contract","patient_id":patient,"order_id":order,"language":"de"}),
    )
    .await;
    // Nobody pays: the parent with access to the form contracts alone
    // (owner 2026-11-18), on the card as well.
    assert!(text.contains("Anna Mutter"), "{text}");
    assert!(!text.contains("Boris Vater"), "{text}");
    assert!(
        !text.contains("Mehrere Auftraggeber haften als Gesamtschuldner"),
        "{text}"
    );
    assert!(
        text.contains("Der Auftraggeber beabsichtigt, das Kind"),
        "{text}"
    );
    assert_eq!(roles, vec!["guardian_1", "agency"]);
    assert_eq!(
        payer_summary_party_names(&app, &bearer, patient).await,
        vec!["Anna Mutter".to_string()]
    );
}

/// Staff name the paying parent in the wizard ("Кто из родителей платит",
/// payer kind `representative`; DEV re-check V-A2, map item 94 «лише
/// платник»): without an answer of the cabinet about the invoice recipient
/// that parent alone is the Auftraggeber of the Rahmenvertrag and the
/// Einzelauftrag, signs them alone, and is the patient card's
/// "Vertragspartei". A cabinet answer that names the other parent as the
/// paying recipient wins.
#[tokio::test]
async fn minor_contract_names_only_the_parent_staff_named_as_payer() {
    let Some((app, pool, admin, bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("spp-lead");
    let parents = joint_custody_parents(&tag);
    let lead = seed_joint_custody_lead(&pool, admin, &tag, &parents, None).await;
    let father: Uuid = parents[1]["id"].as_str().unwrap().parse().unwrap();
    sqlx::query(
        "INSERT INTO lead_payer_declarations(lead_id,payer_kind,payer_representative_id,source_of_funds,payer_informed_at,acts_on_own_account,own_account_answered,payment_method,account_country,account_holder,bank_name,via_third_party) VALUES($1,'representative',$2,'employment',now(),true,true,'bank_transfer','DE','Boris Vater','Musterbank',false)",
    )
    .bind(lead)
    .bind(father)
    .execute(&pool)
    .await
    .unwrap();
    let contract: Uuid = sqlx::query_scalar("INSERT INTO framework_contracts(lead_id,contract_number,status,created_by) VALUES($1,$2,'draft',$3) RETURNING id")
        .bind(lead).bind(format!("FC-{tag}")).bind(admin).fetch_one(&pool).await.unwrap();
    let order: Uuid = sqlx::query_scalar("INSERT INTO orders(source_lead_id,contract_id,order_number,created_by) VALUES($1,$2,$3,$4) RETURNING id")
        .bind(lead).bind(contract).bind(format!("AUF-{tag}")).bind(admin).fetch_one(&pool).await.unwrap();
    seed_quote_for_order(&pool, order, admin, &tag).await;

    for template in ["framework_contract", "single_order"] {
        let (text, roles) = generate_contract_text(
            &app,
            &bearer,
            json!({"template_id":template,"lead_id":lead,"order_id":order,"language":"de"}),
        )
        .await;
        assert!(text.contains("Boris Vater"), "{template}: {text}");
        assert!(text.contains("Elternweg 22"), "{template}: {text}");
        assert!(!text.contains("Anna Mutter"), "{template}: {text}");
        assert!(
            !text.contains("Mehrere Auftraggeber haften als Gesamtschuldner"),
            "{template}: {text}"
        );
        assert_eq!(roles, vec!["guardian_1", "agency"], "{template}");
    }

    // The cabinet named the mother as the recipient who pays: its answer
    // decides.
    set_parent_invoice_recipient(&pool, lead, &parents[0], true).await;
    let (text, roles) = generate_contract_text(
        &app,
        &bearer,
        json!({"template_id":"framework_contract","lead_id":lead,"order_id":order,"language":"de"}),
    )
    .await;
    assert!(text.contains("Anna Mutter"), "{text}");
    assert!(!text.contains("Boris Vater"), "{text}");
    assert_eq!(roles, vec!["guardian_1", "agency"]);

    // A converted lead: the patient card's "Vertragspartei" follows the same
    // rule, the parent matched by the relation's `source_contact_id`.
    let tag = unique_tag("spp-pat");
    let patient = seed_patient(&pool, admin, &tag).await;
    sqlx::query(
        "UPDATE patients SET first_name='Mia',last_name=$2,birth_date='2015-06-07' WHERE id=$1",
    )
    .bind(patient)
    .bind(format!("Kind-{tag}"))
    .execute(&pool)
    .await
    .unwrap();
    let parents = joint_custody_parents(&tag);
    let father: Uuid = parents[1]["id"].as_str().unwrap().parse().unwrap();
    let lead = seed_joint_custody_lead(&pool, admin, &tag, &parents, Some(patient)).await;
    sqlx::query(
        "INSERT INTO lead_payer_declarations(lead_id,payer_kind,payer_representative_id,source_of_funds) VALUES($1,'representative',$2,'employment')",
    )
    .bind(lead)
    .bind(father)
    .execute(&pool)
    .await
    .unwrap();
    for (index, parent) in parents.iter().enumerate() {
        let contact: Uuid = parent["id"].as_str().unwrap().parse().unwrap();
        sqlx::query(
            r#"INSERT INTO patient_relations (patient_id, related_name, relation_type, source_contact_id,
                                              birth_date, address_street, address_zip, address_city)
               VALUES ($1, $2, 'parent', $3, $4::date, $5, '80331', 'München')"#,
        )
        .bind(patient)
        .bind(parent["name"].as_str())
        .bind(contact)
        .bind(parent["birth_date"].as_str())
        .bind(format!("Elternweg {}", index + 21))
        .execute(&pool)
        .await
        .unwrap();
    }
    assert_eq!(
        payer_summary_party_names(&app, &bearer, patient).await,
        vec!["Boris Vater".to_string()]
    );
}

/// The representatives the patient card shows as "Vertragspartei"
/// (`GET /patients/{id}/payer-summary`).
async fn payer_summary_party_names(app: &axum::Router, bearer: &str, patient: Uuid) -> Vec<String> {
    let (status, summary) = json_request(
        app,
        "GET",
        &format!("/api/v1/patients/{patient}/payer-summary"),
        bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    assert_eq!(
        summary["contracting_party"]["kind"], "legal_representatives",
        "{summary}"
    );
    summary["contracting_party"]["representatives"]
        .as_array()
        .unwrap()
        .iter()
        .map(|person| person["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Unconverted and repeat inquiries use their current custody and representative
/// records, even before there is a patient (or while patient relations are stale).
#[tokio::test]
async fn minor_lead_contract_documents_use_the_current_legal_representatives() {
    let Some((app, pool, admin, bearer)) = test_context().await else {
        return;
    };
    for repeat in [false, true] {
        for (scenario, custody, people) in [
            ("mother", "sole_parent", vec![("Anna", "Mutter", "mother")]),
            ("father", "sole_parent", vec![("Boris", "Vater", "father")]),
            (
                "guardian",
                "guardian",
                vec![("Carla", "Vormund", "guardian")],
            ),
            (
                "joint",
                "joint",
                vec![("Anna", "Mutter", "mother"), ("Boris", "Vater", "father")],
            ),
        ] {
            let tag = unique_tag(&format!("lead-family-{scenario}-{repeat}"));
            let contacts = people
                .iter()
                .map(|(first, last, relation)| {
                    json!({
                        "id": Uuid::new_v4(), "name": format!("{first} {last}"),
                        "relation": relation, "birth_date": "1985-03-02",
                        "email": format!("{first}-{tag}@example.test"), "phone": "+49 30 1234567"
                    })
                })
                .collect::<Vec<_>>();
            let patient = if repeat {
                let id = seed_patient(&pool, admin, &tag).await;
                sqlx::query("UPDATE patients SET first_name='Mia',last_name=$2,birth_date='2015-06-07' WHERE id=$1")
                    .bind(id)
                    .bind(format!("Kind-{scenario}"))
                    .execute(&pool)
                    .await
                    .unwrap();
                sqlx::query("INSERT INTO patient_relations(patient_id,related_name,relation_type) VALUES($1,'Veralteter Kontakt','parent')")
                    .bind(id).execute(&pool).await.unwrap();
                Some(id)
            } else {
                None
            };
            let lead: Uuid = sqlx::query_scalar(
                "INSERT INTO leads(first_name,last_name,date_of_birth,email,legal_sex,street_address,zip_code,city,country,citizenships,trusted_contacts,portal_submitted_at,created_by,repeat_patient_id) VALUES('Mia',$1,'2015-06-07',$2,'female','Kinderweg 11','10115','Berlin','DE','{DE}',$3,now(),$4,$5) RETURNING id"
            ).bind(format!("Kind-{scenario}")).bind(format!("child-{tag}@example.test"))
                .bind(json!(contacts)).bind(admin).bind(patient).fetch_one(&pool).await.unwrap();
            sqlx::query("INSERT INTO lead_gwg_declarations(lead_id,custody) VALUES($1,$2)")
                .bind(lead)
                .bind(custody)
                .execute(&pool)
                .await
                .unwrap();
            for (index, (first, last, _)) in people.iter().enumerate() {
                let contact: Uuid = contacts[index]["id"].as_str().unwrap().parse().unwrap();
                sqlx::query(
                    "INSERT INTO lead_representatives(lead_id,contact_id,role,contact_origin,first_name,last_name,citizenships,street,zip,city,country,id_document_type,id_document_number,id_issuing_authority,id_issuing_country,id_issued_on,id_valid_until,country_questions) VALUES($1,$2,'legal_representative','staff',$3,$4,'{DE}',$5,'80331','München','DE','passport',$6,'Stadt München','DE','2020-01-02','2035-01-02',jsonb_build_object('pep_self',false,'pep_related',false,'sanctions_links',false))"
                ).bind(lead).bind(contact).bind(first).bind(last)
                    .bind(format!("Elternweg {}", index+21)).bind(format!("QA-{scenario}-{index}"))
                    .execute(&pool).await.unwrap();
                for kind in ["representative_identity", "representative_authority"] {
                    let document = Uuid::new_v4();
                    sqlx::query("INSERT INTO documents(id,lead_id,auto_name,original_filename,art,category,status,visibility,is_medical,mime_type,version_root_document_id,version_number,uploaded_by) VALUES($1,$2,'Synthetic proof','proof.pdf',$3,'identity','active','internal',false,'application/pdf',$1,1,$4)")
                        .bind(document).bind(lead).bind(kind).bind(admin).execute(&pool).await.unwrap();
                    sqlx::query("INSERT INTO lead_portal_uploads(document_id,lead_id,uploaded_by,access_kind,kind,representative_id) VALUES($1,$2,$3,'guardian',$4,$5)")
                        .bind(document).bind(lead).bind(admin).bind(kind).bind(contact).execute(&pool).await.unwrap();
                }
            }
            let contract: Uuid = sqlx::query_scalar("INSERT INTO framework_contracts(lead_id,contract_number,status,created_by) VALUES($1,$2,'draft',$3) RETURNING id")
                .bind(lead).bind(format!("FC-{tag}")).bind(admin).fetch_one(&pool).await.unwrap();
            let order: Uuid = sqlx::query_scalar("INSERT INTO orders(source_lead_id,patient_id,contract_id,order_number,created_by) VALUES($1,$2,$3,$4,$5) RETURNING id")
                .bind(lead).bind(patient).bind(contract).bind(format!("AUF-{tag}")).bind(admin).fetch_one(&pool).await.unwrap();
            sqlx::query("INSERT INTO lead_payer_declarations(lead_id,payer_kind,payer_type,first_name,last_name,date_of_birth,street,zip,city,country,citizenships,relationship_kind,email,source_of_funds,payer_informed_at,acts_on_own_account,own_account_answered,payment_method,account_country,account_holder,bank_name,via_third_party,cost_estimate_consent_at) VALUES($1,'third_party','person','Externer','Kostenträger','1970-05-01','Zahlweg 1','10115','Berlin','DE','{DE}','relative','payer@example.test','employment',now(),true,true,'bank_transfer','DE','Externer Kostenträger','Musterbank',false,now())")
                .bind(lead).execute(&pool).await.unwrap();
            seed_quote_for_order(&pool, order, admin, &tag).await;
            for patient_entry in [false, true]
                .into_iter()
                .filter(|patient_entry| !patient_entry || repeat)
            {
                for represented in [false, true] {
                    sqlx::query("UPDATE orders SET contracting_party=$2 WHERE id=$1")
                        .bind(order)
                        .bind(represented.then_some("patient_represented"))
                        .execute(&pool)
                        .await
                        .unwrap();
                    for template in [
                        "framework_contract",
                        "single_order",
                        "order_cost_estimate",
                        "cost_coverage_declaration",
                    ] {
                        let mut payload = json!({"template_id":template,"order_id":order,"language":"de",
                        "bindings":{"payer_name":"Externer Kostenträger","payer_street":"Zahlweg 1","payer_zip":"10115","payer_city":"Berlin","payer_country":"DE"}});
                        if patient_entry {
                            payload["patient_id"] = json!(patient.unwrap());
                        } else {
                            payload["lead_id"] = json!(lead);
                        }
                        let (status, body) = json_request(
                            &app,
                            "POST",
                            "/api/v1/documents/generate",
                            &bearer,
                            Some(payload.clone()),
                        )
                        .await;
                        assert_eq!(
                            status,
                            StatusCode::OK,
                            "{scenario} repeat={repeat} {template}: {body}"
                        );
                        let id = body["id"].as_str().unwrap();
                        let (_, detail) = json_request(
                            &app,
                            "GET",
                            &format!("/api/v1/documents/{id}"),
                            &bearer,
                            None,
                        )
                        .await;
                        let (status, bytes) = bytes_request(
                            &app,
                            "GET",
                            &format!("/api/v1/documents/{id}/download"),
                            &bearer,
                        )
                        .await;
                        assert_eq!(status, StatusCode::OK);
                        let text = extract_pdf_text(&bytes);
                        assert!(!text.contains("Veralteter Kontakt"), "{text}");
                        // A Vormund never contracts in their own name (owner
                        // decision 2026-10-25): the child is the Auftraggeber,
                        // represented by the guardian, also where the order
                        // names no party; parents contract in their own name.
                        let child_party = represented || custody == "guardian";
                        // Nobody of the parents pays: the parent with access
                        // to the form is the one Auftraggeber (owner
                        // 2026-11-18) — without a login the first parent.
                        let party = if child_party {
                            &people[..]
                        } else {
                            &people[..1]
                        };
                        if matches!(template, "framework_contract" | "single_order") {
                            assert_eq!(
                                text.contains("im eigenen Namen"),
                                !child_party,
                                "{scenario} {template}: {text}"
                            );
                        }
                        if custody == "guardian" && template != "order_cost_estimate" {
                            assert!(
                                text.contains(
                                    "gesetzlich vertreten durch den Vormund Carla Vormund"
                                ),
                                "{template}: {text}"
                            );
                        }
                        if custody == "guardian" && template == "order_cost_estimate" {
                            assert!(text.contains("Vormund Carla Vormund"), "{text}");
                        }
                        if custody == "guardian"
                            && matches!(template, "framework_contract" | "single_order")
                        {
                            assert!(
                                text.contains("Unterschrift Vormund (ges. Vertreter)"),
                                "{template}: {text}"
                            );
                        }
                        if !child_party && matches!(template, "framework_contract" | "single_order")
                        {
                            assert!(
                                text.contains("zugunsten des Patienten")
                                    || text.contains("zugunsten der Patientin"),
                                "{text}"
                            );
                        }
                        if repeat && template == "order_cost_estimate" {
                            let (status, unchanged) = json_request(
                                &app,
                                "POST",
                                "/api/v1/documents/generate",
                                &bearer,
                                Some(payload.clone()),
                            )
                            .await;
                            assert_eq!(status, StatusCode::OK, "{unchanged}");
                            assert_eq!(unchanged["id"], body["id"]);
                            assert_eq!(unchanged["reused"], true);
                        }
                        // A document made for the previous payer is not reused
                        // once the order names another one (QA 2026-10-31).
                        if repeat && patient_entry && template == "single_order" {
                            let (status, unchanged) = json_request(
                                &app,
                                "POST",
                                "/api/v1/documents/generate",
                                &bearer,
                                Some(payload.clone()),
                            )
                            .await;
                            assert_eq!(status, StatusCode::OK, "{unchanged}");
                            assert_eq!(unchanged["reused"], true, "{unchanged}");
                            sqlx::query(
                                "UPDATE orders SET payer_contact_name = 'Neue Zahlerin' WHERE id = $1",
                            )
                            .bind(order)
                            .execute(&pool)
                            .await
                            .unwrap();
                            let (status, renamed) = json_request(
                                &app,
                                "POST",
                                "/api/v1/documents/generate",
                                &bearer,
                                Some(payload.clone()),
                            )
                            .await;
                            assert_eq!(status, StatusCode::OK, "{renamed}");
                            assert_ne!(renamed["id"], body["id"], "{renamed}");
                            sqlx::query(
                                "UPDATE orders SET payer_contact_name = NULL WHERE id = $1",
                            )
                            .bind(order)
                            .execute(&pool)
                            .await
                            .unwrap();
                        }
                        for (index, (first, last, _)) in party.iter().enumerate() {
                            assert!(
                                text.contains(&format!("{first} {last}")),
                                "{template}: {text}"
                            );
                            if matches!(template, "framework_contract" | "single_order")
                                && !child_party
                            {
                                assert!(
                                    text.contains(&format!("Elternweg {}", index + 21)),
                                    "{template}: {text}"
                                );
                            }
                        }
                        // No invoice recipient answered: one parent contracts
                        // (owner 2026-11-18), no joint debtors.
                        if matches!(template, "framework_contract" | "single_order") && !child_party
                        {
                            assert_eq!(
                                text.contains("Mehrere Auftraggeber haften als Gesamtschuldner"),
                                party.len() == 2,
                                "{template}: {text}"
                            );
                        }
                        let anchors = detail["generated_bindings"]["_signature_anchors"]
                            .as_array()
                            .unwrap();
                        // A numbered frame names the person who signs in it
                        // (QA 2026-10-31).
                        if template != "cost_coverage_declaration" && !patient_entry {
                            for (index, (first, _, _)) in party.iter().enumerate() {
                                let frame = anchors
                                    .iter()
                                    .find(|anchor| {
                                        anchor["role"] == format!("guardian_{}", index + 1)
                                    })
                                    .unwrap();
                                assert_eq!(
                                    frame["email"],
                                    format!("{first}-{tag}@example.test").to_lowercase(),
                                    "{template}: {detail}"
                                );
                            }
                        }
                        let roles = anchors
                            .iter()
                            .filter_map(|anchor| anchor["role"].as_str())
                            .collect::<Vec<_>>();
                        if template == "cost_coverage_declaration" {
                            assert!(roles.contains(&"payer"), "{detail}");
                            assert!(!roles.contains(&"client"), "{detail}");
                            assert!(text.contains(&format!("Mia Kind-{scenario}")), "{text}");
                            // The patient's name only for the payer (QA 2026-11-01).
                            assert!(!text.contains("Geburtsdatum des"), "{text}");
                            if child_party {
                                assert!(text.contains("gesetzlich vertreten durch"), "{text}");
                            } else {
                                if let Some(preview) = body["preview_html"].as_str() {
                                    for (first, last, _) in party {
                                        assert!(
                                            preview.contains(&format!("{first} {last}")),
                                            "{preview}"
                                        );
                                    }
                                } else {
                                    assert_eq!(body["reused"], true);
                                }
                            }
                        } else {
                            assert!(
                                text.contains(&format!("Mia Kind-{scenario}")),
                                "{template}: {text}"
                            );
                            assert_eq!(
                                roles,
                                if party.len() == 2 {
                                    vec!["guardian_1", "agency", "guardian_2"]
                                } else {
                                    vec!["guardian_1", "agency"]
                                },
                                "{detail}"
                            );
                        }
                    }
                }
            }
            if let Some(patient) = patient {
                sqlx::query("UPDATE framework_contracts SET patient_id=$2,lead_id=NULL,contracting_party='patient_represented' WHERE id=$1")
                    .bind(contract).bind(patient).execute(&pool).await.unwrap();
                sqlx::query(
                    "UPDATE orders SET contract_id=NULL,contracting_party=NULL WHERE id=$1",
                )
                .bind(order)
                .execute(&pool)
                .await
                .unwrap();
                let (status, body) = json_request(
                    &app, "POST", "/api/v1/documents/generate", &bearer,
                    Some(json!({"template_id":"framework_contract","patient_id":patient,"order_id":order,"language":"de"})),
                ).await;
                assert_eq!(status, StatusCode::OK, "{body}");
                let (_, bytes) = bytes_request(
                    &app,
                    "GET",
                    &format!(
                        "/api/v1/documents/{}/download",
                        body["id"].as_str().unwrap()
                    ),
                    &bearer,
                )
                .await;
                assert!(extract_pdf_text(&bytes).contains("gesetzlich vertreten durch"));
                sqlx::query("UPDATE orders SET contract_id=$2 WHERE id=$1")
                    .bind(order)
                    .bind(contract)
                    .execute(&pool)
                    .await
                    .unwrap();
                sqlx::query("UPDATE framework_contracts SET patient_id=NULL,lead_id=$2,contracting_party=NULL WHERE id=$1")
                    .bind(contract).bind(lead)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
            sqlx::query("UPDATE orders SET contracting_party='patient' WHERE id=$1")
                .bind(order)
                .execute(&pool)
                .await
                .unwrap();
            let (status, _) = json_request(
                &app,
                "POST",
                "/api/v1/documents/generate",
                &bearer,
                Some(json!({"template_id":"order_cost_estimate","lead_id":lead,"order_id":order})),
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            sqlx::query("UPDATE orders SET contracting_party=NULL WHERE id=$1")
                .bind(order)
                .execute(&pool)
                .await
                .unwrap();
            // The draft may not silently fall back to the child's own signature.
            sqlx::query("UPDATE leads SET trusted_contacts='[]' WHERE id=$1")
                .bind(lead)
                .execute(&pool)
                .await
                .unwrap();
            let (status, _) = json_request(
                &app,
                "POST",
                "/api/v1/documents/generate",
                &bearer,
                Some(json!({"template_id":"order_cost_estimate","lead_id":lead,"order_id":order})),
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        }
    }
}

/// An adult under rechtliche Betreuung (owner decision 2026-10-25, DEV QA
/// F-G1): the Betreuer acts in the adult's name. The contract names the adult
/// as Auftraggeber "vertreten durch" the Betreuer, who signs it; Anlage 1 und
/// 2 and the patient form carry the Betreuer's signature line; the signature
/// package suggests the Betreuer as client signer. Staff naming the patient
/// alone as party keeps the adult's own signature on the contract.
#[tokio::test]
async fn an_adult_under_betreuung_contracts_represented_by_the_betreuer() {
    let Some((app, pool, admin, bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("lead-betreuer");
    let betreuer = Uuid::new_v4();
    let betreuer_email = format!("ute-{tag}@example.test");
    let contacts = json!([{
        "id": betreuer, "name": "Ute Betreuerin", "relation": "guardian",
        "birth_date": "1970-07-08", "email": betreuer_email, "phone": "+49 30 7654321"
    }]);
    let lead: Uuid = sqlx::query_scalar(
        "INSERT INTO leads(first_name,last_name,date_of_birth,email,legal_sex,street_address,zip_code,city,country,citizenships,trusted_contacts,portal_submitted_at,created_by) VALUES('Karl',$1,'1950-01-02',$2,'male','Altenweg 1','10115','Berlin','DE','{DE}',$3,now(),$4) RETURNING id",
    )
    .bind(format!("Betreuter-{tag}"))
    .bind(format!("karl-{tag}@example.test"))
    .bind(&contacts)
    .bind(admin)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO lead_gwg_declarations(lead_id,has_representative,under_guardianship) VALUES($1,true,true)")
        .bind(lead)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO lead_representatives(lead_id,contact_id,role,contact_origin,first_name,last_name,citizenships,street,zip,city,country) VALUES($1,$2,'legal_guardian','staff','Ute','Betreuerin','{DE}','Betreuungsweg 4','80333','München','DE')",
    )
    .bind(lead)
    .bind(betreuer)
    .execute(&pool)
    .await
    .unwrap();
    let contract: Uuid = sqlx::query_scalar("INSERT INTO framework_contracts(lead_id,contract_number,status,created_by) VALUES($1,$2,'draft',$3) RETURNING id")
        .bind(lead).bind(format!("FC-{tag}")).bind(admin).fetch_one(&pool).await.unwrap();
    let order: Uuid = sqlx::query_scalar("INSERT INTO orders(source_lead_id,contract_id,order_number,created_by) VALUES($1,$2,$3,$4) RETURNING id")
        .bind(lead).bind(contract).bind(format!("AUF-{tag}")).bind(admin).fetch_one(&pool).await.unwrap();

    let (text, roles) = generate_contract_text(
        &app,
        &bearer,
        json!({"template_id":"framework_contract","lead_id":lead,"order_id":order,"language":"de"}),
    )
    .await;
    assert!(text.contains(&format!("Karl Betreuter-{tag}")), "{text}");
    assert!(
        text.contains(
            "gesetzlich vertreten durch die/den rechtliche(n) Betreuer/in Ute Betreuerin"
        ),
        "{text}"
    );
    assert!(!text.contains("im eigenen Namen"), "{text}");
    assert!(
        text.contains("Unterschrift Betreuer/in (ges. Vertreter)"),
        "{text}"
    );
    assert_eq!(roles, vec!["guardian_1", "agency"]);

    for template in ["privacy_consents", "confidentiality_release"] {
        let (text, roles) = generate_contract_text(
            &app,
            &bearer,
            json!({"template_id":template,"lead_id":lead,"language":"de"}),
        )
        .await;
        assert!(
            text.contains(
                "gesetzlich vertreten durch die/den rechtliche(n) Betreuer/in Ute Betreuerin,"
            ),
            "{template}: {text}"
        );
        assert!(
            text.contains("Betreuer/in (ges. Vertreter)"),
            "{template}: {text}"
        );
        assert_eq!(roles, vec!["guardian_1"], "{template}");
    }

    // The signature package asks the Betreuer, not the adult, to sign.
    let consent: Uuid = sqlx::query_scalar(
        "SELECT id FROM documents WHERE lead_id = $1 AND generated_template_id = 'privacy_consents'",
    )
    .bind(lead)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, candidates) = json_request(
        &app,
        "GET",
        &format!("/api/v1/signature-packages/candidates?document_id={consent}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{candidates}");
    let clients: Vec<&str> = candidates["suggested_signers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|signer| signer["role"] == "client")
        .filter_map(|signer| signer["email"].as_str())
        .collect();
    assert_eq!(clients, [betreuer_email.as_str()], "{candidates}");

    // Staff named the patient alone as party: the adult signs the contract.
    sqlx::query("UPDATE orders SET contracting_party='patient' WHERE id=$1")
        .bind(order)
        .execute(&pool)
        .await
        .unwrap();
    let (text, roles) = generate_contract_text(
        &app,
        &bearer,
        json!({"template_id":"framework_contract","lead_id":lead,"order_id":order,"language":"de"}),
    )
    .await;
    assert!(!text.contains("vertreten durch"), "{text}");
    assert_eq!(roles, vec!["client", "agency"]);
}

/// § 15 Abs. 4 Nr. 2 GwG: the proofs of the origin of the assets are uploaded
/// with the due-diligence form, listed in its PDF by their stored name, and
/// must belong to the same patient.
#[tokio::test]
async fn enhanced_due_diligence_lists_uploaded_asset_origin_evidence() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("aml-evidence");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let other_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-other")).await;

    let upload_evidence = |owner: Uuid, art: &'static str, file_name: &'static str| {
        let app = app.clone();
        let bearer = admin_bearer.clone();
        async move {
            let (status, body) = multipart_upload(
                &app,
                "/api/v1/documents/upload",
                &bearer,
                &[
                    ("patient_id", owner.to_string()),
                    ("auto_name", format!("Herkunftsnachweis {file_name}")),
                    ("art", art.to_string()),
                    ("category", "compliance_aml".to_string()),
                    ("status", "active".to_string()),
                    ("visibility", "internal".to_string()),
                ],
                file_name,
                "application/pdf",
                b"%PDF-test-binary%",
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            Uuid::parse_str(body["id"].as_str().unwrap()).unwrap()
        }
    };
    let evidence_id =
        upload_evidence(patient_id, "aml_asset_origin_evidence", "Kaufvertrag.pdf").await;
    let foreign_id =
        upload_evidence(other_patient_id, "aml_asset_origin_evidence", "Fremd.pdf").await;
    let other_kind_id = upload_evidence(patient_id, "arztbrief", "Arztbrief.pdf").await;

    let generate = |evidence: Value| {
        let app = app.clone();
        let bearer = admin_bearer.clone();
        async move {
            json_request(
                &app,
                "POST",
                "/api/v1/documents/generate",
                &bearer,
                Some(json!({
                    "template_id": "enhanced_due_diligence",
                    "patient_id": patient_id,
                    "language": "de",
                    "bindings": { "aml_enhanced_due_diligence": {
                        "riskTier": "pep",
                        "internalRiskAnalysis": true,
                        "individualReview": false,
                        "pepBeneficialOwner": false,
                        "highRiskCountryTransaction": false,
                        "highRiskCountryResident": false,
                        "unusualComplexOrLarge": false,
                        "unusualPattern": false,
                        "noLawfulPurpose": false,
                        "riskReason": "Politisch exponierte Person",
                        "assetOrigin": "Verkauf einer Immobilie",
                        "assetOriginEvidence": evidence,
                        "pepContractPartner": true,
                        "pepOfficeFunction": "Abgeordnete",
                        "pepAssetOrigin": "Gehalt",
                        "managerApprovalName": "Leitung Beispiel",
                        "continuousMonitoring": "Prüfung jeder Zahlung",
                        "reviewerName": "Bearbeiter Beispiel",
                        "reviewDate": "2026-10-03"
                    } }
                })),
            )
            .await
        }
    };

    // A proof of another patient, or a document that is no proof, is refused.
    for wrong in [foreign_id, other_kind_id, Uuid::new_v4()] {
        let (status, body) = generate(json!([{ "documentId": wrong }])).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["message"], "Asset origin evidence document not found");
    }

    // The caller's file name is ignored; the stored one is used and printed.
    let (status, generated) = generate(json!([
        { "documentId": evidence_id, "filename": "umbenannt.pdf" },
        { "documentId": evidence_id }
    ]))
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let document_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let stored = &detail["generated_bindings"]["aml_enhanced_due_diligence"]["assetOriginEvidence"];
    assert_eq!(stored.as_array().map(Vec::len), Some(1), "{detail}");
    assert_eq!(stored[0]["documentId"], evidence_id.to_string());
    assert_eq!(stored[0]["filename"], "Kaufvertrag.pdf");
    assert!(stored[0]["uploadedOn"].is_string(), "{detail}");

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = extract_pdf_text(&bytes);
    assert!(
        text.contains("Nachweise zur Herkunft der Vermögenswerte"),
        "{text}"
    );
    assert!(
        text.contains("1. Kaufvertrag.pdf (hochgeladen am"),
        "{text}"
    );
    assert!(!text.contains("umbenannt.pdf"), "{text}");
}

/// TASK-A164: a passport that is already in the patient's file is confirmed as
/// the identity document in place; it does not have to be uploaded again.
#[tokio::test]
async fn passport_on_file_is_confirmed_as_the_identity_document() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("passport-identity");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let upload = |art: &'static str, file_name: &'static str| {
        let app = app.clone();
        let bearer = admin_bearer.clone();
        async move {
            let (status, body) = multipart_upload(
                &app,
                "/api/v1/documents/upload",
                &bearer,
                &[
                    ("patient_id", patient_id.to_string()),
                    ("auto_name", format!("Dokument {file_name}")),
                    ("art", art.to_string()),
                    ("status", "active".to_string()),
                    ("visibility", "internal".to_string()),
                ],
                file_name,
                "application/pdf",
                b"%PDF-test-binary%",
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            Uuid::parse_str(body["id"].as_str().unwrap()).unwrap()
        }
    };
    let passport = upload("passport_scan", "reisepass.pdf").await;
    let letter = upload("arztbrief", "arztbrief.pdf").await;
    let confirm = |document: Uuid| {
        let app = app.clone();
        let bearer = admin_bearer.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/documents/{document}/mark-signed"),
                &bearer,
                Some(json!({ "compliance_kind": "identity" })),
            )
            .await
        }
    };

    // Any other document is still no identity document.
    let (status, body) = confirm(letter).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let (status, body) = confirm(passport).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (kind, verified): (Option<String>, bool) = sqlx::query_as(
        "SELECT compliance_kind, signed_at IS NOT NULL FROM documents WHERE id = $1",
    )
    .bind(passport)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kind.as_deref(), Some("identity"));
    assert!(verified);
    let identity_verified: Option<bool> = sqlx::query_scalar(
        "SELECT (legal_status->>'identity_verified')::boolean FROM patients WHERE id = $1",
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(identity_verified, Some(true));
}

/// Phase 3b: the payer's own documents are fixed legal templates of a lead.
/// For a patient, for a lead without a third-party payer or before the payer
/// sent its answers they are refused; the statement about the payer is
/// signed by the payer alone.
#[tokio::test]
async fn the_payers_documents_are_lead_documents_of_a_third_party() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("payer-docs");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, date_of_birth, qualification_status,
                              compliance_status, intake_source, portal_submitted_at)
           VALUES ('Mia', 'Muster', $1, DATE '1990-02-03', 'qualified', 'signed',
                   'staff_wizard', now())
           RETURNING id"#,
    )
    .bind(format!("{tag}@example.com"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let generate = |template: &str, context: Value| {
        let mut body = json!({ "template_id": template, "language": "de", "status": "active" });
        for (key, value) in context.as_object().unwrap() {
            body[key.as_str()] = value.clone();
        }
        body
    };

    let (status, catalog) = json_request(
        &app,
        "GET",
        "/api/v1/documents/templates",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for template in [
        "payer_self_disclosure",
        "patient_payer_statement",
        "payer_cost_estimate",
    ] {
        let listed = catalog["templates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == template)
            .unwrap_or_else(|| panic!("{template} missing"));
        assert_eq!(listed["default_visibility"], "internal");
        assert_eq!(listed["is_medical"], false);
        assert_eq!(listed["supported_languages"], json!(["de"]));
        // Never for a patient.
        let (status, body) = json_request(
            &app,
            "POST",
            "/api/v1/documents/generate",
            &admin_bearer,
            Some(generate(template, json!({ "patient_id": patient_id }))),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{template}: {body}"
        );
        // No free-form text on a fixed legal document.
        let (status, body) = json_request(
            &app,
            "POST",
            "/api/v1/documents/generate",
            &admin_bearer,
            Some(generate(
                template,
                json!({ "lead_id": lead_id, "title_override": "Etwas anderes" }),
            )),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{template}: {body}"
        );
    }

    // Nobody else pays.
    for (template, code) in [
        ("payer_self_disclosure", "payer_not_submitted"),
        (
            "patient_payer_statement",
            "payer_declaration_not_third_party",
        ),
    ] {
        let (status, body) = json_request(
            &app,
            "POST",
            "/api/v1/documents/generate",
            &admin_bearer,
            Some(generate(template, json!({ "lead_id": lead_id }))),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{template}: {body}"
        );
        assert_eq!(body["error"], code, "{body}");
    }
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(
            "payer_cost_estimate",
            json!({ "lead_id": lead_id }),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // A third party named by the patient: the statement about it, signed by
    // the payer alone; the self-disclosure waits for the payer's answers.
    sqlx::query(
        r#"INSERT INTO lead_payer_declarations (
               lead_id, payer_kind, payer_type, first_name, last_name, relationship_kind,
               email, contact_consent_at, source_of_funds)
           VALUES ($1, 'third_party', 'person', 'Viktor', 'Zahler', 'friend',
                   'viktor.zahler@example.com', now(), 'savings')"#,
    )
    .bind(lead_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(
            "payer_self_disclosure",
            json!({ "lead_id": lead_id }),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "payer_not_submitted", "{body}");
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(
            "patient_payer_statement",
            json!({ "lead_id": lead_id }),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let document_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();
    let row = sqlx::query(
        "SELECT art, category, visibility, is_medical, generated_bindings FROM documents WHERE id = $1",
    )
    .bind(document_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.get::<String, _>("art"), "patient_payer_statement");
    assert_eq!(row.get::<String, _>("category"), "compliance_aml");
    assert_eq!(row.get::<String, _>("visibility"), "internal");
    assert!(!row.get::<bool, _>("is_medical"));
    let roles = row.get::<Value, _>("generated_bindings")["_signature_anchors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|anchor| anchor["role"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(roles, ["payer"]);
    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = extract_pdf_text(&bytes);
    assert!(
        text.contains("Erklärung zur Kostenübernahme durch Dritte"),
        "{text}"
    );
    assert!(text.contains("Viktor Zahler"), "{text}");
    assert!(text.contains("Freund/in"), "{text}");
    assert!(!text.contains("Prüfstufe"), "{text}");
}

/// The lead's patient form (owner request 2026-10-08): an internal document
/// of a lead, generated only after the lead sent the request and only from
/// what the server stored; the reason of the request never goes into it.
#[tokio::test]
async fn the_leads_patient_form_is_generated_after_the_request_was_sent() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("lead-form");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, phone, date_of_birth, citizenships,
                              street_address, zip_code, city, country, qualification_status,
                              compliance_status, intake_source)
           VALUES ('Anna', 'Muster', $1, '+49 30 100001', DATE '1988-04-12', ARRAY['UA', 'DE'],
                   'Musterweg 1', '10115', 'Berlin', 'DE', 'qualified', 'pending',
                   'staff_wizard')
           RETURNING id"#,
    )
    .bind(format!("{tag}@example.com"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let generate = |context: Value| {
        let mut body = json!({
            "template_id": "lead_self_disclosure",
            "language": "de",
            "status": "active",
        });
        for (key, value) in context.as_object().unwrap() {
            body[key.as_str()] = value.clone();
        }
        body
    };

    let (status, catalog) = json_request(
        &app,
        "GET",
        "/api/v1/documents/templates",
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let listed = catalog["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "lead_self_disclosure")
        .expect("lead_self_disclosure missing");
    assert_eq!(listed["default_visibility"], "internal");
    assert_eq!(listed["category"], "compliance_aml");
    assert_eq!(listed["is_medical"], false);
    assert_eq!(listed["supported_languages"], json!(["de"]));

    // Never for a patient, never with free-form text.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(json!({ "patient_id": patient_id }))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(
            json!({ "lead_id": lead_id, "title_override": "Etwas anderes" }),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // The lead answered in the cabinet, including the reason of the request,
    // but has not sent the request yet.
    sqlx::query(
        r#"INSERT INTO lead_gwg_declarations (
               lead_id, salutation, birth_place, birth_country, pep_self, pep_related,
               sanctions_links, occupation, request_reason)
           VALUES ($1, 'ms', 'Kyiv', 'UA', false, false, false, 'Lehrerin',
                   'Zweitmeinung zur Knie-OP')"#,
    )
    .bind(lead_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO lead_payer_declarations (
               lead_id, payer_kind, source_of_funds, self_funds_source, self_funds_description,
               payment_method, expected_total_eur)
           VALUES ($1, 'self', 'savings', 'savings', 'Ersparnisse aus dem Gehalt', 'cash',
                   8000)"#,
    )
    .bind(lead_id)
    .execute(&pool)
    .await
    .unwrap();
    // The patient fills the cabinet ("Patient füllt aus"): nothing before
    // the request is sent.
    sqlx::query(
        "UPDATE leads SET wizard_state = jsonb_set(COALESCE(wizard_state, '{}'::jsonb), '{step1_fill_mode}', '\"patient\"') WHERE id = $1",
    )
    .bind(lead_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(json!({ "lead_id": lead_id }))),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "lead_request_not_sent", "{body}");

    // Sent: the form is generated from the stored answers; what the client
    // sends as bindings does not change it.
    sqlx::query("UPDATE leads SET portal_submitted_at = now() WHERE id = $1")
        .bind(lead_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(json!({
            "lead_id": lead_id,
            "bindings": { "party_city": "Fremdstadt" },
        }))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let document_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();
    let row = sqlx::query(
        r#"SELECT art, category, visibility, is_medical, generated_template_id, lead_id,
                  patient_id, generated_bindings
           FROM documents WHERE id = $1"#,
    )
    .bind(document_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.get::<String, _>("art"), "lead_self_disclosure");
    assert_eq!(row.get::<String, _>("category"), "compliance_aml");
    assert_eq!(row.get::<String, _>("visibility"), "internal");
    assert!(!row.get::<bool, _>("is_medical"));
    assert_eq!(
        row.get::<Option<String>, _>("generated_template_id")
            .as_deref(),
        Some("lead_self_disclosure")
    );
    assert_eq!(row.get::<Option<Uuid>, _>("lead_id"), Some(lead_id));
    assert_eq!(row.get::<Option<Uuid>, _>("patient_id"), None);
    let roles = row.get::<Value, _>("generated_bindings")["_signature_anchors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|anchor| anchor["role"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(roles, ["client"]);
    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = extract_pdf_text(&bytes);
    for expected in [
        "Patientenformular",
        "Anna Muster",
        "Frau",
        "Kyiv (Ukraine)",
        "Ukraine, Deutschland",
        "Musterweg 1, 10115 Berlin, Deutschland",
        "wird von GMED erfasst",
        "Ich zahle selbst.",
        // The payment route of the base form (QA 2026-10-10 B5); an older
        // expected total is no longer printed (owner 2026-10-23).
        "Bevorzugte Zahlungsart für Rechnungen Barzahlung",
        "Herkunft der Mittel Ersparnisse",
        "Ersparnisse aus dem Gehalt",
        "Beruf Lehrerin",
        "Ich bin eine politisch exponierte Person (PEP) nein",
        "Ich versichere, dass meine Angaben richtig und vollständig sind.",
        "Unterschrift Patient/in",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    // No order yet: no order number; no word of a separate check of cash.
    for absent in [
        "Voraussichtlicher Gesamtbetrag",
        "Zweitmeinung",
        "Knie",
        "Fremdstadt",
        "Prüfstufe",
        "Risiko",
        "Auftrags-Nr.",
        "gesonderte Prüfung",
    ] {
        assert!(!text.contains(absent), "{absent} in {text}");
    }
    // DEV 2026-10-24: a second click after a network error made a second v1
    // beside the first; another document of the form is a new version of it.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(json!({ "lead_id": lead_id }))),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "document_version_exists", "{body}");
    assert_eq!(body["document_id"], json!(document_id), "{body}");
    // A draft edited after submission must never be printed with the old
    // declaration timestamp. The API guard also applies to direct callers.
    // An answer waits for a send only while GMED asks a follow-up block.
    sqlx::query(
        r#"INSERT INTO lead_risk_assessments (lead_id, started_at, status, requested_blocks)
           VALUES ($1, now(), 'awaiting_answers', ARRAY['A'])"#,
    )
    .bind(lead_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE leads SET city = 'Hamburg', portal_field_updates =
           jsonb_build_object('city', jsonb_build_object('at', portal_submitted_at + interval '1 second'))
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(
            json!({ "lead_id": lead_id, "replace_document_id": document_id }),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "lead_request_changed_since_submit");
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM documents WHERE lead_id = $1 AND generated_template_id = 'lead_self_disclosure'",
    )
    .bind(lead_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1, "refused generation must not create a document");
    sqlx::query("UPDATE leads SET portal_submitted_at = portal_submitted_at + interval '2 seconds' WHERE id = $1")
        .bind(lead_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, fresh) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(
            json!({ "lead_id": lead_id, "replace_document_id": document_id }),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{fresh}");
    let replaces: Option<Uuid> =
        sqlx::query_scalar("SELECT replaces_document_id FROM documents WHERE id = $1")
            .bind(Uuid::parse_str(fresh["id"].as_str().unwrap()).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(replaces, Some(document_id));
    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!(
            "/api/v1/documents/{}/download",
            fresh["id"].as_str().unwrap()
        ),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let fresh_text = extract_pdf_text(&bytes);
    assert!(fresh_text.contains("10115 Hamburg"), "{fresh_text}");
    assert!(!fresh_text.contains("10115 Berlin"), "{fresh_text}");

    // PROD 2026-11-30: the lead saved a follow-up answer and did not send it;
    // staff released the check, which closes the follow-up. Nothing can be
    // sent any more, so the form no longer waits for a send.
    let fresh_id = Uuid::parse_str(fresh["id"].as_str().unwrap()).unwrap();
    sqlx::query(
        r#"UPDATE leads SET portal_field_updates = portal_field_updates ||
           jsonb_build_object('billing', jsonb_build_object(
               'at', portal_submitted_at + interval '1 second', 'kind', 'self'))
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .execute(&pool)
    .await
    .unwrap();
    let intake_changed = |expected: bool| {
        let (app, admin_bearer) = (app.clone(), admin_bearer.clone());
        async move {
            let (status, intake) = json_request(
                &app,
                "GET",
                &format!("/api/v1/leads/{lead_id}/portal-intake"),
                &admin_bearer,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{intake}");
            assert_eq!(intake["changed_since_submit"], expected, "{intake}");
        }
    };
    intake_changed(true).await;
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(
            json!({ "lead_id": lead_id, "replace_document_id": fresh_id }),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "lead_request_changed_since_submit");
    sqlx::query("UPDATE lead_risk_assessments SET status = 'released' WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&pool)
        .await
        .unwrap();
    intake_changed(false).await;
    let (status, released) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(
            json!({ "lead_id": lead_id, "replace_document_id": fresh_id }),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released}");

    // The state that lead is in today: the released check was reassessed to
    // «clear» at level 1 with the stored cash trigger and no requested block.
    // Cash alone opens no cabinet block, so nothing waits for a send either.
    sqlx::query(
        r#"UPDATE lead_risk_assessments
           SET status = 'clear', level = 1, points = 3, patient_points = 3,
               requested_blocks = '{}', triggers = $2
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(json!([{
        "key": "T9",
        "subject": "patient",
        "variant": null,
        "points": 3,
        "knockout": false,
        "first_fired_at": "2026-11-18T16:38:37Z",
        "last_fired_at": "2026-11-18T16:38:37Z",
        "active": true,
    }]))
    .execute(&pool)
    .await
    .unwrap();
    intake_changed(false).await;
    let (status, cleared) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(generate(json!({
            "lead_id": lead_id,
            "replace_document_id": released["id"],
        }))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
}

/// Owner decision 2026-10-23: staff who fill the lead's data in themselves
/// ("Ich fülle aus", no cabinet submission) make the patient form from the
/// lead's data; it says "Angaben aufgenommen durch GMED" instead of the
/// portal's time and carries the marker that a later cabinet submission
/// supersedes it.
#[tokio::test]
async fn staff_make_the_patient_form_from_the_data_they_recorded() {
    let Some((app, pool, _admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("lead-form-gmed");
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, phone, date_of_birth, citizenships,
                              street_address, zip_code, city, country, qualification_status,
                              compliance_status, intake_source)
           VALUES ('Bruno', 'Beispiel', $1, '+49 30 100002', DATE '1979-02-03', ARRAY['DE'],
                   'Beispielweg 2', '10115', 'Berlin', 'DE', 'qualified', 'pending',
                   'staff_wizard')
           RETURNING id"#,
    )
    .bind(format!("{tag}@example.com"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &admin_bearer,
        Some(json!({
            "template_id": "lead_self_disclosure",
            "language": "de",
            "status": "active",
            "lead_id": lead_id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let document_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();
    let bindings: Value =
        sqlx::query_scalar("SELECT generated_bindings FROM documents WHERE id = $1")
            .bind(document_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(bindings["_recorded_by_gmed"], true, "{bindings}");
    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = extract_pdf_text(&bytes);
    assert!(text.contains("Bruno Beispiel"), "{text}");
    assert!(text.contains("Angaben aufgenommen durch GMED"), "{text}");
    assert!(!text.contains("über das Patientenportal"), "{text}");

    // Signed, it is the patient form of the conversion — until the lead sends
    // the request through the cabinet: then it is made anew from that data.
    sqlx::query("UPDATE documents SET signed_at = now() WHERE id = $1")
        .bind(document_id)
        .execute(&pool)
        .await
        .unwrap();
    let readiness = |app: axum::Router, bearer: String| async move {
        let (status, detail) = json_request(
            &app,
            "GET",
            &format!("/api/v1/leads/{lead_id}"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        detail["readiness"]["checks"]
            .as_array()
            .and_then(|checks| {
                checks
                    .iter()
                    .find(|check| check["key"] == "self_disclosure_signed")
            })
            .and_then(|check| check["passed"].as_bool())
    };
    assert_eq!(
        readiness(app.clone(), admin_bearer.clone()).await,
        Some(true)
    );
    sqlx::query("UPDATE leads SET portal_submitted_at = now() WHERE id = $1")
        .bind(lead_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        readiness(app.clone(), admin_bearer.clone()).await,
        Some(false)
    );
}

/// Security review F-022: a translation PDF carries the original's pages, so
/// exporting it needs the download right on the original, and the saved
/// translation follows the original's current rules when it is downloaded.
#[tokio::test]
async fn translation_export_and_download_follow_the_originals_download_right() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("f022");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    let manager_bearer = auth_header_for(manager_id, "patient_manager");
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;
    // Without a stored PDF the original's text is the annex of the translation.
    let source_id = seed_document(
        &pool,
        admin_id,
        patient_id,
        appointment_id,
        "internal",
        false,
        "arztbrief",
        &tag,
    )
    .await;

    let translation_body = json!({
        "source_language": "de",
        "target_language": "ru",
        "source_text": "Diagnosen",
        "translated_text": "Диагнозы",
        "provider": "manual"
    });
    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{source_id}/translations"),
        &manager_bearer,
        Some(translation_body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let translated_id =
        Uuid::parse_str(created["translated_document_id"].as_str().unwrap()).unwrap();
    let (status, _) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{translated_id}/download"),
        &manager_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The manager keeps view and use of the original, but loses its download.
    seed_direct_document_rule(
        &pool,
        manager_id,
        "patient_manager",
        source_id,
        "download",
        "deny",
        admin_id,
    )
    .await;

    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{source_id}/translations"),
        &manager_bearer,
        Some(translation_body),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{translated_id}/translations/render-pdf"),
        &manager_bearer,
        Some(json!({ "translated_text": "Диагнозы 2" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, _) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{translated_id}/download"),
        &manager_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Listing the translations of the original stays open (view and use).
    let (status, listed) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{source_id}/translations"),
        &manager_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");

    // A newer version of the translation is still made from the original.
    let (status, rendered) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{translated_id}/translations/render-pdf"),
        &admin_bearer,
        Some(json!({ "translated_text": "Диагнозы 3" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rendered}");
    let newest_id: Uuid = sqlx::query_scalar(
        "SELECT translated_document_id FROM document_translations WHERE id = $1",
    )
    .bind(Uuid::parse_str(created["id"].as_str().unwrap()).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_ne!(newest_id, translated_id);
    let (status, _) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{newest_id}/download"),
        &manager_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // The CEO keeps both.
    let (status, _) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{newest_id}/download"),
        &admin_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// Security review F-081: the merged signed package carries every member
/// document, so it is handed out only while the caller may still view and
/// download each of them, not by the rules copied when it was signed.
#[tokio::test]
async fn signed_package_download_rechecks_every_member_document() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("f081");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    let manager_bearer = auth_header_for(manager_id, "patient_manager");
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let appointment_id =
        seed_appointment(&pool, patient_id, provider_id, doctor_id, admin_id, &tag).await;

    let mut documents = Vec::new();
    for (suffix, art) in [
        ("first", "arztbrief"),
        ("second", "befund"),
        ("package", "signed_document_package"),
    ] {
        let document_id = seed_document(
            &pool,
            admin_id,
            patient_id,
            appointment_id,
            "internal",
            false,
            art,
            &format!("{tag}-{suffix}"),
        )
        .await;
        store_synthetic_file(&pool, document_id).await;
        documents.push(document_id);
    }
    let (first, second, package) = (documents[0], documents[1], documents[2]);
    let request_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO document_signature_requests(
               id, source_document_id, requested_by, source_sha256, source_context, signers,
               provider_account, test_mode, status, result_document_id, report_storage_key,
               report_sha256, signed_sha256, is_package)
           VALUES ($1, $2, $3, 'h', '{}', '[]', 'demo', true, 'completed', $4, 'r', 'r', 's', true)"#,
    )
    .bind(request_id)
    .bind(first)
    .bind(admin_id)
    .bind(package)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO document_signature_members(
               request_id, document_id, position, sha256, source_context, result_document_id)
           VALUES ($1, $2, 1, $3, '{}', $4)"#,
    )
    .bind(request_id)
    .bind(second)
    .bind("0".repeat(64))
    .bind(package)
    .execute(&pool)
    .await
    .unwrap();

    let download = |bearer: String| {
        let app = app.clone();
        async move {
            bytes_request(
                &app,
                "GET",
                &format!("/api/v1/documents/{package}/download"),
                &bearer,
            )
            .await
            .0
        }
    };
    assert_eq!(download(manager_bearer.clone()).await, StatusCode::OK);

    // A deny on one member document, added after signing, closes the package.
    seed_direct_document_rule(
        &pool,
        manager_id,
        "patient_manager",
        second,
        "view",
        "deny",
        admin_id,
    )
    .await;
    assert_eq!(
        download(manager_bearer.clone()).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(download(admin_bearer.clone()).await, StatusCode::OK);

    // So does a download deny on the package's first document.
    sqlx::query(
        "UPDATE staff_user_access_rules SET revoked_at = now() WHERE user_id = $1 AND resource_id = $2",
    )
    .bind(manager_id)
    .bind(second)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(download(manager_bearer.clone()).await, StatusCode::OK);
    seed_direct_document_rule(
        &pool,
        manager_id,
        "patient_manager",
        first,
        "download",
        "deny",
        admin_id,
    )
    .await;
    assert_eq!(download(manager_bearer).await, StatusCode::FORBIDDEN);
}

/// Medical specialty is its own field (owner 2026-12-13): a DERMA prescription
/// keeps «MED · Рецепт» as its category. A specialty sent as the category
/// (older clients, classifier suggestions) moves to the specialty field.
#[tokio::test]
async fn medical_specialty_is_stored_apart_from_the_category() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("doc-specialty");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    let (status, upload_body) = multipart_upload(
        &app,
        "/api/v1/documents/upload",
        &admin_bearer,
        &[
            ("patient_id", patient_id.to_string()),
            ("art", "medical_report".to_string()),
            ("category", "medical_derma".to_string()),
            ("status", "active".to_string()),
            ("visibility", "internal".to_string()),
        ],
        &format!("derma-{tag}.pdf"),
        "application/pdf",
        b"%PDF-derma%",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{upload_body}");
    let document_id = Uuid::parse_str(upload_body["id"].as_str().unwrap()).unwrap();

    let detail = |app: axum::Router, bearer: String| async move {
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{document_id}"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        body
    };
    let body = detail(app.clone(), admin_bearer.clone()).await;
    assert_eq!(body["category"], "medical");
    assert_eq!(body["medical_specialty"], "medical_derma");
    assert_eq!(body["is_medical"], true);
    assert_eq!(body["access_category"], "medical");

    let (status, update_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &admin_bearer,
        Some(json!({
            "category": "medical_prescription",
            "medical_specialty": "medical_derma",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{update_body}");
    let body = detail(app.clone(), admin_bearer.clone()).await;
    assert_eq!(body["category"], "medical_prescription");
    assert_eq!(body["medical_specialty"], "medical_derma");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &admin_bearer,
        Some(json!({ "medical_specialty": "finance" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents?patient_id={patient_id}&category=medical_derma"),
        &admin_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list_body}");
    let listed = list_body
        .as_array()
        .or_else(|| list_body["items"].as_array())
        .cloned()
        .unwrap_or_default();
    assert!(
        listed
            .iter()
            .any(|item| item["id"] == document_id.to_string()),
        "{list_body}"
    );

    let (status, update_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/update"),
        &admin_bearer,
        Some(json!({ "medical_specialty": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{update_body}");
    let body = detail(app.clone(), admin_bearer.clone()).await;
    assert_eq!(body["category"], "medical_prescription");
    assert!(body["medical_specialty"].is_null());
}
