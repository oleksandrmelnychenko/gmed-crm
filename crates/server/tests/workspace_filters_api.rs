use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::{jwt, password};
use gmed_server::settings::{SettingsCache, TokenSettings};
use gmed_server::state::AppState;
const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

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
    let body = match body {
        Some(v) => Body::from(serde_json::to_vec(&v).unwrap()),
        None => Body::empty(),
    };

    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(body)
        .unwrap();

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap_or(json!(null));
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
        .unwrap();
    (status, bytes.to_vec())
}

fn unique_tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

fn parse_date(value: &str) -> chrono::NaiveDate {
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").expect("valid test date")
}

fn parse_utc_datetime(value: &str) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(value)
        .expect("valid test datetime")
        .with_timezone(&chrono::Utc)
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

fn auth_header_for(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (
                patient_id, first_name, last_name, birth_date, gender, created_by
           ) VALUES (
                $1, $2, $3, '1990-01-01', 'diverse', $4
           ) RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("First {tag}"))
    .bind(format!("Last {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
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
    seed_provider_with_type(pool, tag, "medical", &format!("Country {tag}")).await
}

async fn seed_provider_with_type(
    pool: &PgPool,
    tag: &str,
    provider_type: &str,
    country: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, fachbereich, address_country)
           VALUES ($1, $2, $3, $4, $5)
           RETURNING id"#,
    )
    .bind(format!("Clinic {tag}"))
    .bind(provider_type)
    .bind(format!("City {tag}"))
    .bind(format!("Fach {tag}"))
    .bind(country)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn taxonomy_node_id(pool: &PgPool, code: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM provider_taxonomy_nodes WHERE code = $1")
        .bind(code)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|_| panic!("taxonomy node {code} must be seeded"))
}

async fn assign_primary_provider_taxonomy(pool: &PgPool, provider_id: Uuid, code: &str) -> Uuid {
    let taxonomy_node_id = taxonomy_node_id(pool, code).await;
    sqlx::query(
        r#"UPDATE provider_taxonomy_assignments
           SET is_primary = FALSE
           WHERE provider_id = $1"#,
    )
    .bind(provider_id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO provider_taxonomy_assignments (provider_id, taxonomy_node_id, is_primary)
           VALUES ($1, $2, TRUE)
           ON CONFLICT (provider_id, taxonomy_node_id)
           DO UPDATE SET is_primary = TRUE"#,
    )
    .bind(provider_id)
    .bind(taxonomy_node_id)
    .execute(pool)
    .await
    .unwrap();
    taxonomy_node_id
}

async fn seed_doctor(pool: &PgPool, provider_id: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO provider_doctors (provider_id, name, fachbereich)
           VALUES ($1, $2, $3)
           RETURNING id"#,
    )
    .bind(provider_id)
    .bind(format!("Doctor {tag}"))
    .bind(format!("Fach {tag}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient_diagnosis(
    pool: &PgPool,
    patient_id: Uuid,
    provider_id: Uuid,
    doctor_id: Option<Uuid>,
    treating_doctor_id: Option<Uuid>,
    label: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patient_diagnoses (
                patient_id, provider_id, doctor_id, treating_doctor_id,
                kind, label, certainty, status, source_mode
           ) VALUES (
                $1, $2, $3, $4, 'main', $5, 'bestaetigt', 'active', 'intern'
           )
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(treating_doctor_id)
    .bind(label)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_service(pool: &PgPool, provider_id: Uuid, name: &str, description: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO service_catalog (
                provider_id, service_name, description, price, currency, valid_from
           ) VALUES (
                $1, $2, $3, 100.0, 'EUR', '2026-01-01'
           ) RETURNING id"#,
    )
    .bind(provider_id)
    .bind(name)
    .bind(description)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_agency_service_catalog_item(
    pool: &PgPool,
    created_by: Uuid,
    service_key: &str,
    service_name: &str,
    valid_from: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO agency_service_catalog (
                service_key, service_name, description, unit_label,
                unit_price, currency, vat_rate, is_active, valid_from, created_by
           ) VALUES (
                $1, $2, $3, 'hour',
                95.0, 'EUR', 19.0, true, $4, $5
           )
           ON CONFLICT (service_key) DO UPDATE
           SET service_name = EXCLUDED.service_name,
               description = EXCLUDED.description,
               unit_label = EXCLUDED.unit_label,
               unit_price = EXCLUDED.unit_price,
               currency = EXCLUDED.currency,
               vat_rate = EXCLUDED.vat_rate,
               is_active = true,
               valid_from = EXCLUDED.valid_from,
               valid_to = NULL,
               updated_by = EXCLUDED.created_by
           RETURNING id"#,
    )
    .bind(service_key)
    .bind(service_name)
    .bind(format!("{service_name} seeded for tests"))
    .bind(parse_date(valid_from))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn deactivate_agency_service_catalog_item(pool: &PgPool, service_key: &str) {
    sqlx::query("UPDATE agency_service_catalog SET is_active = false WHERE service_key = $1")
        .bind(service_key)
        .execute(pool)
        .await
        .unwrap();
}

struct ProviderConciergeServiceSeed<'a> {
    patient_id: Uuid,
    provider_id: Uuid,
    created_by: Uuid,
    service_kind: &'a str,
    title: &'a str,
    vendor_name: &'a str,
    status: &'a str,
}

async fn seed_provider_concierge_service(
    pool: &PgPool,
    seed: ProviderConciergeServiceSeed<'_>,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO concierge_services (
                patient_id, provider_id, service_kind, title, status,
                vendor_name, created_by
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7
           ) RETURNING id"#,
    )
    .bind(seed.patient_id)
    .bind(seed.provider_id)
    .bind(seed.service_kind)
    .bind(seed.title)
    .bind(seed.status)
    .bind(seed.vendor_name)
    .bind(seed.created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_order(
    pool: &PgPool,
    patient_id: Uuid,
    created_by: Uuid,
    order_number: &str,
    phase: &str,
    status: &str,
    needs_description: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO orders (
                order_number, patient_id, phase, status, needs_description, created_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6
           ) RETURNING id"#,
    )
    .bind(order_number)
    .bind(patient_id)
    .bind(phase)
    .bind(status)
    .bind(needs_description)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_leistung(
    pool: &PgPool,
    order_id: Uuid,
    provider_id: Uuid,
    doctor_id: Uuid,
    description: &str,
) {
    sqlx::query(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, vat_rate, provider_id, doctor_id
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7
           )"#,
    )
    .bind(order_id)
    .bind(description)
    .bind(1.0_f64)
    .bind(150.0_f64)
    .bind(19.0_f64)
    .bind(provider_id)
    .bind(doctor_id)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_leistung_returning_id(
    pool: &PgPool,
    order_id: Uuid,
    provider_id: Uuid,
    doctor_id: Uuid,
    description: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, vat_rate, provider_id, doctor_id
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(description)
    .bind(1.0_f64)
    .bind(150.0_f64)
    .bind(19.0_f64)
    .bind(provider_id)
    .bind(doctor_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[allow(clippy::too_many_arguments)]
async fn seed_appointment(
    pool: &PgPool,
    patient_id: Uuid,
    provider_id: Uuid,
    doctor_id: Uuid,
    created_by: Uuid,
    title: &str,
    status: &str,
    date: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO appointments (
                patient_id, provider_id, doctor_id, appointment_type, title, date, status, created_by
           ) VALUES (
                $1, $2, $3, 'medical', $4, $5, $6, $7
           ) RETURNING id"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(title)
    .bind(parse_date(date))
    .bind(status)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[allow(clippy::too_many_arguments)]
async fn seed_appointment_with_type(
    pool: &PgPool,
    patient_id: Uuid,
    provider_id: Uuid,
    doctor_id: Uuid,
    created_by: Uuid,
    title: &str,
    status: &str,
    date: &str,
    appointment_type: &str,
    location: Option<&str>,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO appointments (
                patient_id, provider_id, doctor_id, appointment_type, title, date, status, location, created_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9
           ) RETURNING id"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(appointment_type)
    .bind(title)
    .bind(parse_date(date))
    .bind(status)
    .bind(location)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[allow(clippy::too_many_arguments)]
async fn seed_appointment_slot(
    pool: &PgPool,
    patient_id: Uuid,
    provider_id: Uuid,
    doctor_id: Uuid,
    created_by: Uuid,
    title: &str,
    status: &str,
    date: &str,
    appointment_type: &str,
    time_start: Option<&str>,
    time_end: Option<&str>,
    interpreter_id: Option<Uuid>,
) -> Uuid {
    let parsed_start = time_start.map(|value| {
        chrono::NaiveTime::parse_from_str(value, "%H:%M").expect("valid appointment time_start")
    });
    let parsed_end = time_end.map(|value| {
        chrono::NaiveTime::parse_from_str(value, "%H:%M").expect("valid appointment time_end")
    });

    sqlx::query_scalar(
        r#"INSERT INTO appointments (
                patient_id, provider_id, doctor_id, interpreter_id, appointment_type, title,
                date, time_start, time_end, status, created_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10, $11
           ) RETURNING id"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(interpreter_id)
    .bind(appointment_type)
    .bind(title)
    .bind(parse_date(date))
    .bind(parsed_start)
    .bind(parsed_end)
    .bind(status)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_case(
    pool: &PgPool,
    patient_id: Uuid,
    manager_id: Uuid,
    case_code: &str,
    status: &str,
    reason: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO cases (
                case_id, patient_id, manager_id, status, hauptanfragegrund
           ) VALUES (
                $1, $2, $3, $4, $5
           ) RETURNING id"#,
    )
    .bind(case_code)
    .bind(patient_id)
    .bind(manager_id)
    .bind(status)
    .bind(reason)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn leads_list_supports_search_and_status_filters() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("lead-filter");
    let archived_tag = format!("{tag}-archived");

    sqlx::query(
        r#"INSERT INTO leads (
                first_name, last_name, source, country, qualification_status, created_by
           ) VALUES ($1, 'Match', 'Referral', 'UA', 'qualified', $2)"#,
    )
    .bind(tag.clone())
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        r#"INSERT INTO leads (
                first_name, last_name, source, country, qualification_status, created_by
           ) VALUES ($1, 'Archive', 'Referral', 'UA', 'archived', $2)"#,
    )
    .bind(archived_tag.clone())
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/leads?search={tag}&status=qualified"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["qualification_status"], "qualified");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/leads?search={archived_tag}&status=archived&include_archived=true"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["qualification_status"], "archived");
}

/// QA 2026-10-12, A2-05: the lead list finds a lead by its full name as the
/// row shows it ("Mia MusterAR"), in any order and case, also with an empty
/// middle name between the two.
#[tokio::test]
async fn leads_list_search_matches_the_full_name_word_by_word() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("leadname").replace('-', "");
    let last_name = format!("Muster{tag}");
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (
                first_name, middle_name, last_name, source, country, qualification_status, created_by
           ) VALUES ('Mia', '', $1, 'manual', 'DE', 'new', $2)
           RETURNING id"#,
    )
    .bind(&last_name)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let found = |query: String| {
        let (app, bearer) = (&app, &bearer);
        async move {
            let (status, body) = json_request(
                app,
                "GET",
                &format!("/api/v1/leads?search={}", query.replace(' ', "%20")),
                bearer,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body.as_array()
                .unwrap()
                .iter()
                .any(|item| item["id"] == lead_id.to_string())
        }
    };
    for query in [
        format!("Mia {last_name}"),
        format!("{last_name} Mia"),
        format!("  mia   {}  ", last_name.to_lowercase()),
        last_name.clone(),
        "Mia".to_string(),
    ] {
        assert!(found(query.clone()).await, "{query}");
    }
    for query in [format!("Mia {last_name}x"), format!("Ben {last_name}")] {
        assert!(!found(query.clone()).await, "{query}");
    }
}

#[tokio::test]
async fn orders_list_supports_search_phase_and_provider_doctor_filters() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("order-filter");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;

    let matching_order = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("A-{tag}"),
        "execution",
        "active",
        &format!("Need {tag}"),
    )
    .await;
    seed_leistung(
        &pool,
        matching_order,
        provider_id,
        doctor_id,
        &format!("Service {tag}"),
    )
    .await;

    let other_patient = seed_patient(&pool, admin_id, &format!("{tag}-other")).await;
    let other_order = seed_order(
        &pool,
        other_patient,
        admin_id,
        &format!("A-{tag}-other"),
        "discovery",
        "active",
        "Other need",
    )
    .await;
    seed_leistung(&pool, other_order, provider_id, doctor_id, "Other service").await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!(
            "/api/v1/orders?search={tag}&phase=execution&provider_id={provider_id}&doctor_id={doctor_id}"
        ),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["phase"], "execution");
    assert_eq!(items[0]["patient_id"], patient_id.to_string());
}

#[tokio::test]
async fn orders_and_debt_queue_support_provider_taxonomy_filter() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("order-taxonomy-filter");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let reha_provider_id = seed_provider(&pool, &format!("{tag}-reha")).await;
    let reha_doctor_id = seed_doctor(&pool, reha_provider_id, &format!("{tag}-reha")).await;
    let pharmacy_provider_id = seed_provider(&pool, &format!("{tag}-pharmacy")).await;
    let pharmacy_doctor_id =
        seed_doctor(&pool, pharmacy_provider_id, &format!("{tag}-pharmacy")).await;
    assign_primary_provider_taxonomy(&pool, reha_provider_id, "medical_reha_clinics").await;
    assign_primary_provider_taxonomy(&pool, pharmacy_provider_id, "medical_pharmacies").await;
    let reha_group_id = taxonomy_node_id(&pool, "medical_reha_care").await;

    let reha_order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("A-{tag}-reha"),
        "execution",
        "active",
        &format!("Reha order {tag}"),
    )
    .await;
    seed_leistung(
        &pool,
        reha_order_id,
        reha_provider_id,
        reha_doctor_id,
        &format!("Reha service {tag}"),
    )
    .await;

    let pharmacy_order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("A-{tag}-pharmacy"),
        "execution",
        "active",
        &format!("Pharmacy order {tag}"),
    )
    .await;
    seed_leistung(
        &pool,
        pharmacy_order_id,
        pharmacy_provider_id,
        pharmacy_doctor_id,
        &format!("Pharmacy service {tag}"),
    )
    .await;

    for order_id in [reha_order_id, pharmacy_order_id] {
        sqlx::query(
            r#"INSERT INTO order_debt_management (order_id, status, note, next_review_at)
               VALUES ($1, 'payment_plan', $2, now() + interval '1 day')
               ON CONFLICT (order_id) DO UPDATE
               SET status = EXCLUDED.status,
                   note = EXCLUDED.note,
                   next_review_at = EXCLUDED.next_review_at"#,
        )
        .bind(order_id)
        .bind(format!("Debt workflow {tag}"))
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::query(
        r#"INSERT INTO external_invoices (
                order_id, patient_id, provider_id, external_invoice_number,
                invoice_date, due_date, amount_net, amount_vat, amount_gross,
                status, created_by
           ) VALUES (
                $1, $2, $3, $4,
                $5, $6, 100.0, 19.0, 119.0,
                'expected', $7
           )"#,
    )
    .bind(reha_order_id)
    .bind(patient_id)
    .bind(reha_provider_id)
    .bind(format!("EXT-{tag}-reha"))
    .bind(parse_date("2030-02-01"))
    .bind(parse_date("2030-02-10"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders?search={tag}&provider_taxonomy_node_id={reha_group_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], reha_order_id.to_string());

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/debt-management?provider_taxonomy_node_id={reha_group_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let debt_items = body.as_array().unwrap();
    assert!(
        debt_items
            .iter()
            .any(|item| item["order_id"] == reha_order_id.to_string())
    );
    assert!(
        !debt_items
            .iter()
            .any(|item| item["order_id"] == pharmacy_order_id.to_string())
    );

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{reha_order_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let leistungen = detail["leistungen"].as_array().unwrap();
    assert_eq!(
        leistungen[0]["provider_taxonomy_node_code"],
        "medical_reha_clinics"
    );
    let external_invoices = detail["external_invoices"].as_array().unwrap();
    assert_eq!(
        external_invoices[0]["provider_taxonomy_node_code"],
        "medical_reha_clinics"
    );
}

#[tokio::test]
async fn patients_list_supports_provider_and_doctor_filters_across_appointments_and_orders() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-provider-filter");
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;

    let appointment_patient = seed_patient(&pool, admin_id, &format!("{tag}-apt")).await;
    seed_appointment(
        &pool,
        appointment_patient,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Appointment {tag}"),
        "confirmed",
        "2026-04-18",
    )
    .await;

    let order_patient = seed_patient(&pool, admin_id, &format!("{tag}-order")).await;
    let order_id = seed_order(
        &pool,
        order_patient,
        admin_id,
        &format!("O-{tag}"),
        "execution",
        "active",
        "Need provider-doctor linked service",
    )
    .await;
    seed_leistung(
        &pool,
        order_id,
        provider_id,
        doctor_id,
        &format!("Service {tag}"),
    )
    .await;

    let other_provider_id = seed_provider(&pool, &format!("{tag}-other")).await;
    let other_doctor_id = seed_doctor(&pool, other_provider_id, &format!("{tag}-other")).await;
    let hidden_patient = seed_patient(&pool, admin_id, &format!("{tag}-hidden")).await;
    seed_appointment(
        &pool,
        hidden_patient,
        other_provider_id,
        other_doctor_id,
        admin_id,
        "Other appointment",
        "confirmed",
        "2026-04-19",
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients?provider_id={provider_id}&doctor_id={doctor_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 2);
    let ids: Vec<_> = items
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert!(ids.contains(&appointment_patient.to_string().as_str()));
    assert!(ids.contains(&order_patient.to_string().as_str()));
    assert!(!ids.contains(&hidden_patient.to_string().as_str()));
}

async fn patient_search_matches(
    app: &axum::Router,
    bearer: &str,
    query: &str,
    patient_id: Uuid,
) -> bool {
    let encoded = query.replace(' ', "%20");
    let (status, body) = json_request(
        app,
        "GET",
        &format!("/api/v1/patients?search={encoded}"),
        bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let needle = patient_id.to_string();
    body.as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["id"].as_str())
        .any(|id| id == needle)
}

#[tokio::test]
async fn patients_list_search_matches_contact_full_name_and_insurance() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("psearch");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    // Give the patient distinctive contact + insurance identifiers to search by.
    let email = format!("mail-{tag}@example.org");
    let phone = format!("PHN-{tag}");
    let insurance = format!("INS-{tag}");
    sqlx::query(
        r#"UPDATE patients
           SET email = $2, phone_primary = $3, insurance_number = $4
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind(&email)
    .bind(&phone)
    .bind(&insurance)
    .execute(&pool)
    .await
    .unwrap();

    // Widened search scope: each identifier must now match (regression for search-scope audit).
    assert!(
        patient_search_matches(&app, &bearer, &format!("mail-{tag}"), patient_id).await,
        "email should be searchable"
    );
    assert!(
        patient_search_matches(&app, &bearer, &phone, patient_id).await,
        "phone_primary should be searchable"
    );
    assert!(
        patient_search_matches(&app, &bearer, &insurance, patient_id).await,
        "insurance_number should be searchable"
    );
    assert!(
        patient_search_matches(
            &app,
            &bearer,
            &format!("First {tag} Last {tag}"),
            patient_id
        )
        .await,
        "full name (first + last) should match via concatenation"
    );
    // Word by word, in any order (QA 2026-10-12, A2-05).
    assert!(
        patient_search_matches(
            &app,
            &bearer,
            &format!("Last {tag} First {tag}"),
            patient_id
        )
        .await,
        "full name in reverse order should match word by word"
    );
    // No digits: the phone digit matching must not match the tag's digits.
    assert!(
        !patient_search_matches(&app, &bearer, "First zzznomatchforthispatient", patient_id).await,
        "every word must occur"
    );
    // Existing per-column coverage must still work.
    assert!(
        patient_search_matches(&app, &bearer, &format!("PT-{tag}"), patient_id).await,
        "patient_id should still be searchable"
    );
    // Negative control: an unrelated token must not match. Uses no digits so the
    // phone digit-matching can't coincidentally match the tag's uuid digits.
    assert!(
        !patient_search_matches(&app, &bearer, "zzznomatchforthispatient", patient_id).await,
        "non-matching token must not return the patient"
    );

    // German umlaut/eszett tolerance: a query typed without a German keyboard (ASCII
    // digraphs ue/oe/ae/ss) must match stored text that contains the real umlauts.
    let de_tag = unique_tag("psearch-de");
    let de_patient = seed_patient(&pool, admin_id, &de_tag).await;
    let de_surname = format!("Müßner-{de_tag}"); // contains ü and ß
    sqlx::query("UPDATE patients SET last_name = $2 WHERE id = $1")
        .bind(de_patient)
        .bind(&de_surname)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        patient_search_matches(&app, &bearer, &format!("Muessner-{de_tag}"), de_patient).await,
        "ASCII digraph form (ue, ss) must match stored umlauts (ü, ß)"
    );
    assert!(
        patient_search_matches(&app, &bearer, &format!("MUESSNER-{de_tag}"), de_patient).await,
        "German digraph matching must be case-insensitive"
    );
    // And the real umlaut surname is still found by its own patient_id row.
    assert!(
        patient_search_matches(&app, &bearer, &format!("PT-{de_tag}"), de_patient).await,
        "patient_id still matches alongside German-folded name search"
    );

    // Phone format tolerance: a formatted number is found by its bare digits.
    sqlx::query("UPDATE patients SET phone_primary = $2 WHERE id = $1")
        .bind(patient_id)
        .bind("+49 170 1234567")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        patient_search_matches(&app, &bearer, "1701234567", patient_id).await,
        "phone search must ignore spacing/punctuation (digit-normalized)"
    );
}

#[tokio::test]
async fn order_detail_includes_provider_and_doctor_chain_for_leistungen() {
    let Some((app, pool, admin_id, ceo_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("order-detail-chain");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("O-{tag}"),
        "execution",
        "active",
        "Needs linked provider and doctor details",
    )
    .await;
    seed_leistung(
        &pool,
        order_id,
        provider_id,
        doctor_id,
        &format!("Cardio package {tag}"),
    )
    .await;

    let billing_id = if let Some(existing) = sqlx::query_scalar(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role = 'billing'
           ORDER BY created_at
           LIMIT 1"#,
    )
    .fetch_optional(&pool)
    .await
    .unwrap()
    {
        existing
    } else {
        seed_user(&pool, &tag, "billing").await
    };
    let billing_bearer = auth_header_for(billing_id, "billing");

    // A role with the medical view reads the whole chain.
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let leistungen = body["leistungen"].as_array().unwrap();
    assert_eq!(leistungen.len(), 1);
    assert_eq!(leistungen[0]["provider_id"], provider_id.to_string());
    assert_eq!(leistungen[0]["doctor_id"], doctor_id.to_string());
    assert_eq!(leistungen[0]["provider_name"], format!("Clinic {tag}"));
    assert_eq!(leistungen[0]["doctor_name"], format!("Doctor {tag}"));

    // Billing bills the clinic's services and reads the clinic; the doctor is
    // medical data, which Billing does not see.
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let leistungen = body["leistungen"].as_array().unwrap();
    assert_eq!(leistungen.len(), 1);
    assert_eq!(leistungen[0]["provider_id"], provider_id.to_string());
    assert_eq!(leistungen[0]["provider_name"], format!("Clinic {tag}"));
    assert!(leistungen[0]["doctor_id"].is_null(), "{body}");
    assert!(leistungen[0]["doctor_name"].is_null(), "{body}");
    assert!(
        !body.to_string().contains(&format!("Doctor {tag}")),
        "{body}"
    );
}

#[tokio::test]
async fn billing_sees_order_leistung_vat_and_cost_passthrough_fields() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("billing-leistung-values");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = if let Some(existing) = sqlx::query_scalar(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role = 'billing'
           ORDER BY created_at
           LIMIT 1"#,
    )
    .fetch_optional(&pool)
    .await
    .unwrap()
    {
        existing
    } else {
        seed_user(&pool, &tag, "billing").await
    };

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("O-{tag}"),
        "execution",
        "active",
        "Billing intake values",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, first_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Organisation der Behandlung",
            "quantity": 2.0,
            "unit_price": 150.0,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "notes": "Default VAT service"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let first_id = first_body["id"].as_str().unwrap().to_string();

    let (status, second_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Clinic invoice passthrough",
            "quantity": 1.0,
            "unit_price": 480.0,
            "vat_rate": 0.0,
            "is_cost_passthrough": true,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "notes": "External invoice"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let second_id = second_body["id"].as_str().unwrap().to_string();

    let first_row = sqlx::query(
        "SELECT vat_rate::text AS vat_rate, is_cost_passthrough FROM order_leistungen WHERE id = $1",
    )
    .bind(Uuid::parse_str(&first_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    let second_row = sqlx::query(
        "SELECT vat_rate::text AS vat_rate, is_cost_passthrough FROM order_leistungen WHERE id = $1",
    )
    .bind(Uuid::parse_str(&second_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();

    let first_vat = first_row.try_get::<String, _>("vat_rate").unwrap();
    assert!(first_vat == "19" || first_vat == "19.0");
    assert!(!first_row.try_get::<bool, _>("is_cost_passthrough").unwrap());
    let second_vat = second_row.try_get::<String, _>("vat_rate").unwrap();
    assert!(second_vat == "0" || second_vat == "0.0");
    assert!(
        second_row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap()
    );

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 2);

    let default_item = items
        .iter()
        .find(|item| item["id"] == first_id)
        .expect("default VAT leistung visible");
    let passthrough_item = items
        .iter()
        .find(|item| item["id"] == second_id)
        .expect("cost passthrough leistung visible");

    assert_eq!(default_item["is_cost_passthrough"], false);
    assert_eq!(passthrough_item["is_cost_passthrough"], true);
    assert_eq!(default_item["provider_id"], provider_id.to_string());
    assert_eq!(passthrough_item["doctor_id"], doctor_id.to_string());
}

#[tokio::test]
async fn cost_passthrough_leistung_auto_links_single_supporting_document() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("leistung-supporting-doc");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &format!("{tag}-billing"), "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("O-{tag}"),
        "execution",
        "active",
        "Supporting document auto-link",
    )
    .await;

    let supporting_document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, order_id, auto_name, original_filename, art, category,
                status, visibility, is_medical, version_root_document_id, version_number, uploaded_by
           ) VALUES (
                $1, $2, $3, $4, $5, 'receipt', 'payment',
                'active', 'released_internal', false, $1, 1, $6
           )"#,
    )
    .bind(supporting_document_id)
    .bind(patient_id)
    .bind(order_id)
    .bind("Clinic receipt")
    .bind("receipt.pdf")
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, created_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Clinic passthrough",
            "quantity": 1.0,
            "unit_price": 480.0,
            "vat_rate": 0.0,
            "is_cost_passthrough": true,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "notes": "External receipt-backed service"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let leistung_id = Uuid::parse_str(created_body["id"].as_str().unwrap()).unwrap();

    let linked_doc_id: Option<Uuid> =
        sqlx::query_scalar("SELECT external_document_id FROM order_leistungen WHERE id = $1")
            .bind(leistung_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(linked_doc_id, Some(supporting_document_id));

    let (status, order_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let leistungen = order_body["leistungen"].as_array().unwrap();
    let item = leistungen
        .iter()
        .find(|item| item["id"] == leistung_id.to_string())
        .expect("linked leistung");
    assert_eq!(
        item["external_document_id"],
        supporting_document_id.to_string()
    );
    assert_eq!(item["external_document_auto_name"], "Clinic receipt");
    assert_eq!(item["external_document_filename"], "receipt.pdf");
}

#[tokio::test]
async fn external_invoices_round_trip_through_order_detail_and_status_update() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("external-invoice-order");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &format!("{tag}-billing"), "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("O-{tag}"),
        "execution",
        "active",
        "External invoice order",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, created_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/external-invoices"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "external_invoice_number": format!("EXT-{tag}"),
            "invoice_date": "2026-04-10",
            "due_date": "2026-04-20",
            "amount_net": 100.0,
            "amount_vat": 19.0,
            "amount_gross": 119.0,
            "status": "received",
            "notes": "Inbound clinic invoice"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let external_invoice_id =
        Uuid::parse_str(created_body["id"].as_str().expect("external invoice id")).unwrap();

    let (status, order_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = order_detail["external_invoices"]
        .as_array()
        .expect("external invoice array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], external_invoice_id.to_string());
    assert_eq!(items[0]["provider_id"], provider_id.to_string());
    assert_eq!(items[0]["status"], "received");
    assert_eq!(items[0]["amount_gross"].as_str(), Some("119"));

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/external-invoices/{external_invoice_id}/update"),
        &billing_bearer,
        Some(json!({ "status": "approved" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/external-invoices/{external_invoice_id}/update"),
        &billing_bearer,
        Some(json!({ "status": "paid", "paid_by": "patient" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    let row = sqlx::query(
        r#"SELECT status, paid_at
           FROM external_invoices
           WHERE id = $1"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.try_get::<String, _>("status").unwrap(), "paid");
    assert!(
        row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("paid_at")
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn external_invoice_deadline_scheduler_marks_overdue_and_notifies_billing() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("external-invoice-scheduler");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &format!("{tag}-billing"), "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("O-{tag}"),
        "execution",
        "active",
        "External invoice overdue",
    )
    .await;

    // Approving a supplier invoice is a finance decision.
    let finance_bearer = auth_header_for(billing_id, "billing");
    let due_date = (gmed_server::app_time::today() - chrono::Duration::days(3)).to_string();

    let (status, created_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/external-invoices"),
        &finance_bearer,
        Some(json!({
            "provider_id": provider_id,
            "external_invoice_number": format!("EXT-DUE-{tag}"),
            "due_date": due_date,
            "amount_net": 480.0,
            "amount_vat": 0.0,
            "amount_gross": 480.0,
            "status": "received"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let external_invoice_id =
        Uuid::parse_str(created_body["id"].as_str().expect("external invoice id")).unwrap();
    // In review until approved (QA T5-40).
    let (status, approved) = json_request(
        &app,
        "POST",
        &format!("/api/v1/external-invoices/{external_invoice_id}/approve"),
        &finance_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "approve: {approved}");

    let state = AppState::new(
        pool.clone(),
        TEST_SECRET,
        SettingsCache::new(TokenSettings::default()),
    );
    let first_summary =
        gmed_server::routes::orders::run_external_invoice_deadline_scheduler_once(&state)
            .await
            .expect("first external invoice run");
    assert_eq!(first_summary.overdue_marked, 1);
    assert!(first_summary.notifications_created >= 1);

    let second_summary =
        gmed_server::routes::orders::run_external_invoice_deadline_scheduler_once(&state)
            .await
            .expect("second external invoice run");
    assert_eq!(second_summary.overdue_marked, 0);
    assert_eq!(second_summary.notifications_created, 0);

    let row = sqlx::query(
        r#"SELECT status
           FROM external_invoices
           WHERE id = $1"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.try_get::<String, _>("status").unwrap(), "overdue");

    let notifications: i64 = sqlx::query_scalar(
        r#"SELECT count(*)
           FROM user_notifications
           WHERE user_id = $1
             AND kind = 'external_invoice_overdue'
             AND entity_type = 'order'
             AND entity_id = $2"#,
    )
    .bind(billing_id)
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(notifications, 1);
}

#[tokio::test]
async fn only_patient_manager_can_approve_delivered_leistung_for_billing_flow() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("billing-approve");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("O-{tag}"),
        "execution",
        "active",
        "Delivered leistung approval",
    )
    .await;
    let leistung_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, vat_rate, provider_id, doctor_id
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind("Delivered interpreter and coordination package")
    .bind(1.0_f64)
    .bind(150.0_f64)
    .bind(19.0_f64)
    .bind(provider_id)
    .bind(doctor_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query(
        "UPDATE order_leistungen SET status = 'delivered', delivered_at = now() WHERE id = $1",
    )
    .bind(leistung_id)
    .execute(&pool)
    .await
    .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{leistung_id}/approve"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{leistung_id}/approve"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let approved_item = body["leistungen"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == leistung_id.to_string())
        .cloned()
        .expect("approved leistung present in billing detail");

    assert_eq!(approved_item["status"], "approved");
    assert!(approved_item["approved_at"].as_str().is_some());
}

#[tokio::test]
async fn appointments_list_supports_context_and_date_filters() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-filter");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;

    seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Appointment {tag}"),
        "confirmed",
        "2026-04-18",
    )
    .await;

    seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Non matching",
        "planned",
        "2026-05-02",
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!(
            "/api/v1/appointments?search={tag}&status=confirmed&provider_id={provider_id}&doctor_id={doctor_id}&date_from=2026-04-01&date_to=2026-04-30"
        ),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["status"], "confirmed");
    assert_eq!(items[0]["provider_id"], provider_id.to_string());
    assert_eq!(items[0]["doctor_id"], doctor_id.to_string());
}

#[tokio::test]
async fn appointments_calendar_week_returns_every_day_of_a_busy_week() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-busy-week");
    let provider_id = seed_provider(&pool, &tag).await;
    // Week of Monday 2025-10-06: five appointments on Monday, 205 on Friday.
    // Newest-first with a 200-row cap returned only Friday. The week lies in the
    // past, so every still-planned visit is also an attention item.
    let monday_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"WITH busy_patients AS (
               INSERT INTO patients (
                    patient_id, first_name, last_name, birth_date, gender, created_by
               )
               SELECT format('PT-%s-%s', $1::text, n), format('Busy %s', n),
                      format('Week %s', n), DATE '1990-01-01', 'diverse', $2
               FROM generate_series(1, 210) AS n
               RETURNING id
           ), numbered AS (
               SELECT id, row_number() OVER (ORDER BY id) AS n
               FROM busy_patients
           ), inserted AS (
               INSERT INTO appointments (
                    patient_id, provider_id, appointment_type, title, date, status, created_by
               )
               SELECT id, $3, 'medical', format('Busy week %s', n),
                      CASE WHEN n <= 5 THEN DATE '2025-10-06' ELSE DATE '2025-10-10' END,
                      'planned', $2
               FROM numbered
               RETURNING id, date
           )
           SELECT id FROM inserted WHERE date = DATE '2025-10-06' ORDER BY id"#,
    )
    .bind(&tag)
    .bind(admin_id)
    .bind(provider_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(monday_ids.len(), 5);

    for path in [
        "/api/v1/appointments?date_from=2025-10-06&date_to=2025-10-12",
        "/api/v1/appointments/meta/attention?date_from=2025-10-06&date_to=2025-10-12",
    ] {
        let (status, body) = json_request(&app, "GET", path, &bearer, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        let items = body.as_array().unwrap();
        assert_eq!(items.len(), 210, "{path}");
        let dates = items
            .iter()
            .map(|item| item["date"].as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        assert!(
            dates.is_sorted(),
            "{path}: a calendar window is chronological"
        );
        assert_eq!(dates.first().map(String::as_str), Some("2025-10-06"));
        for monday_id in &monday_ids {
            assert!(
                items.iter().any(|item| item["id"] == monday_id.to_string()),
                "{path}: Monday appointment {monday_id} is missing"
            );
        }
    }

    // An open-ended list keeps the newest-first order and the smaller cap.
    let (status, body) = json_request(&app, "GET", "/api/v1/appointments", &bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 200);
    let dates = items
        .iter()
        .map(|item| item["date"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert!(dates.is_sorted_by(|newer, older| newer >= older));
}

#[tokio::test]
async fn appointments_list_and_attention_support_provider_taxonomy_filter() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-taxonomy-filter");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let reha_provider_id = seed_provider(&pool, &format!("{tag}-reha")).await;
    let reha_doctor_id = seed_doctor(&pool, reha_provider_id, &format!("{tag}-reha")).await;
    let pharmacy_provider_id = seed_provider(&pool, &format!("{tag}-pharmacy")).await;
    let pharmacy_doctor_id =
        seed_doctor(&pool, pharmacy_provider_id, &format!("{tag}-pharmacy")).await;
    assign_primary_provider_taxonomy(&pool, reha_provider_id, "medical_reha_clinics").await;
    assign_primary_provider_taxonomy(&pool, pharmacy_provider_id, "medical_pharmacies").await;
    let reha_group_id = taxonomy_node_id(&pool, "medical_reha_care").await;

    seed_appointment(
        &pool,
        patient_id,
        reha_provider_id,
        reha_doctor_id,
        admin_id,
        &format!("Reha appointment {tag}"),
        "confirmed",
        "2026-04-18",
    )
    .await;
    seed_appointment(
        &pool,
        patient_id,
        pharmacy_provider_id,
        pharmacy_doctor_id,
        admin_id,
        &format!("Pharmacy appointment {tag}"),
        "confirmed",
        "2026-04-19",
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments?search={tag}&provider_taxonomy_node_id={reha_group_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["provider_id"], reha_provider_id.to_string());
    assert_eq!(items[0]["title"], format!("Reha appointment {tag}"));

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/meta/attention?search={tag}&provider_taxonomy_node_id={reha_group_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let attention_items = body.as_array().unwrap();
    assert_eq!(attention_items.len(), 1);
    assert_eq!(
        attention_items[0]["provider_id"],
        reha_provider_id.to_string()
    );
}

#[tokio::test]
async fn medical_appointments_support_care_path_kind_round_trip_and_filtering() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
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
            .any(|item| { item["id"] == appointment_id && item["care_path_kind"] == "preventive" })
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
            .any(|item| { item["id"] == appointment_id && item["care_path_kind"] == "control" })
    );
}

#[tokio::test]
async fn medical_appointment_requires_provider_or_explicit_opt_out() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-medical-provider-binding");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let base_payload = json!({
        "patient_id": patient_id,
        "owner_user_id": pm_id,
        "appointment_type": "medical",
        "title": format!("Unbound medical appointment {tag}"),
        "date": "2026-08-14",
        "time_start": "11:00",
        "time_end": "11:30",
        "location": "To be confirmed"
    });

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &pm_bearer,
        Some(base_payload.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("provider")
    );

    let mut opt_out_payload = base_payload;
    opt_out_payload["skip_medical_provider_binding"] = json!(true);
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &pm_bearer,
        Some(opt_out_payload),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let appointment_id = body["id"].as_str().unwrap();

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["type"], "medical");
    assert!(detail["provider_id"].is_null());
    assert!(detail["doctor_id"].is_null());
}

#[tokio::test]
async fn non_medical_appointments_reject_non_regular_care_path_kind() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-care-path-invalid");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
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
async fn cases_list_supports_search_and_status_filters() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-filter");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_case(
        &pool,
        patient_id,
        admin_id,
        &format!("C-{tag}"),
        "open",
        &format!("Reason {tag}"),
    )
    .await;

    let other_patient = seed_patient(&pool, admin_id, &format!("{tag}-other")).await;
    seed_case(
        &pool,
        other_patient,
        admin_id,
        &format!("C-{tag}-other"),
        "closed",
        "Other reason",
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases?search={tag}&status=open"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["status"], "open");
    assert_eq!(items[0]["patient_id"], patient_id.to_string());
}

#[tokio::test]
async fn case_doctor_registry_metadata_and_fk_round_trip_work() {
    let Some((app, pool, admin_id, ceo_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-doctor-fk");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let non_medical_provider_id =
        seed_provider_with_type(&pool, &format!("{tag}-travel"), "non_medical", "Austria").await;
    let non_medical_doctor_id =
        seed_doctor(&pool, non_medical_provider_id, &format!("{tag}-guide")).await;

    let (status, doctors_body) =
        json_request(&app, "GET", "/api/v1/cases/meta/doctors", &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let doctors = doctors_body.as_array().expect("doctors array");
    assert!(
        doctors.iter().any(|item| {
            item["id"] == doctor_id.to_string() && item["provider_id"] == provider_id.to_string()
        }),
        "expected seeded doctor in case doctor registry metadata"
    );
    assert!(
        doctors
            .iter()
            .all(|item| item["id"] != non_medical_doctor_id.to_string()),
        "case doctor registry metadata must not include non-medical provider staff"
    );

    let (status, created_body) = json_request(
        &app,
        "POST",
        "/api/v1/cases",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "hauptanfragegrund": "Doctor FK case",
            "zuweiser_doctor_id": doctor_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = Uuid::parse_str(created_body["id"].as_str().expect("created case id")).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/procedures"),
        &ceo_bearer,
        Some(json!({
            "items": [{
                "case_id": case_id,
                "performed_on": "2026-04-01",
                "label": "Shoulder surgery",
                "provider_id": provider_id,
                "doctor_id": doctor_id,
                "note": "registry linked"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/medications"),
        &ceo_bearer,
        Some(json!({
            "items": [{
                "handelsname": "Medication A",
                "wirkstoff": "Medication A",
                "category": "dauer",
                "status": "aktiv",
                "provider_id": provider_id,
                "doctor_id": doctor_id
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["zuweiser_doctor_id"], doctor_id.to_string());
    assert_eq!(body["zuweiser"], format!("Doctor {tag}"));

    let (status, clinical) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/clinical"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        clinical["procedures"][0]["doctor_id"],
        doctor_id.to_string()
    );
    assert_eq!(
        clinical["procedures"][0]["doctor_name"],
        format!("Doctor {tag}")
    );
    assert_eq!(
        clinical["medications"][0]["doctor_id"],
        doctor_id.to_string()
    );
    assert_eq!(
        clinical["medications"][0]["doctor_name"],
        format!("Doctor {tag}")
    );
}

#[tokio::test]
async fn permanent_medication_expiry_scheduler_creates_confirmation_work_without_duplicates() {
    let Some((app, pool, admin_id, ceo_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-medication-expiry");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let expired_on = (gmed_server::app_time::today() - chrono::Duration::days(2)).to_string();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/medications"),
        &ceo_bearer,
        Some(json!({
            "items": [{
                "handelsname": "Atorvastatin",
                "wirkstoff": "Atorvastatin",
                "category": "dauer",
                "status": "aktiv",
                "einnahme_bis": expired_on,
                "staerke": "20 mg"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"], 1);

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/clinical"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let medications = detail["medications"].as_array().expect("medication array");
    assert_eq!(medications.len(), 1);
    assert_eq!(medications[0]["einnahme_bis"], expired_on);
    assert_eq!(medications[0]["category"], "dauer");
    assert_eq!(medications[0]["status"], "aktiv");
    let medication_id =
        Uuid::parse_str(medications[0]["id"].as_str().expect("medication id")).unwrap();

    let state = AppState::new(
        pool.clone(),
        TEST_SECRET,
        SettingsCache::new(TokenSettings::default()),
    );
    let first_summary = gmed_server::routes::cases::run_medication_expiry_scheduler_once(&state)
        .await
        .expect("first medication expiry run");
    assert_eq!(first_summary.events_created, 1);
    assert_eq!(first_summary.notifications_created, 1);

    let second_summary = gmed_server::routes::cases::run_medication_expiry_scheduler_once(&state)
        .await
        .expect("second medication expiry run");
    assert_eq!(second_summary.events_created, 0);
    assert_eq!(second_summary.notifications_created, 0);

    let pending_events: i64 = sqlx::query_scalar(
        r#"SELECT count(*)
           FROM medication_expiry_events
           WHERE patient_medication_id = $1
             AND status = 'pending_confirmation'"#,
    )
    .bind(medication_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(pending_events, 1);

    let notification_count: i64 = sqlx::query_scalar(
        r#"SELECT count(*)
           FROM user_notifications
           WHERE user_id = $1
             AND kind = 'medication_expiry_confirmation'
             AND entity_type = 'patient'
             AND entity_id = $2"#,
    )
    .bind(pm_id)
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(notification_count, 1);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/medications/{medication_id}/expiry-confirm"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    let confirmed_events: i64 = sqlx::query_scalar(
        r#"SELECT count(*)
           FROM medication_expiry_events
           WHERE patient_medication_id = $1
             AND status = 'confirmed'"#,
    )
    .bind(medication_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(confirmed_events, 1);
}

#[tokio::test]
async fn case_cardiology_subflow_round_trip_works() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-cardiology");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, created_body) = json_request(
        &app,
        "POST",
        "/api/v1/cases",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "hauptanfragegrund": "Cardiology case"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = Uuid::parse_str(created_body["id"].as_str().expect("created case id")).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/symptome"),
        &pm_bearer,
        Some(json!({
            "items": [{
                "beschreibung": "Chest pain on exertion",
                "fachrichtung": "cardiology"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/cardiology"),
        &pm_bearer,
        Some(json!({
            "is_relevant": true,
            "chest_pain": true,
            "dyspnea": true,
            "palpitations": false,
            "syncope": false,
            "edema": false,
            "known_diagnosis": "Hypertension",
            "prior_cardiac_workup": "Echo 2025",
            "cardiovascular_risk_factors": "Smoking history",
            "anticoagulation": "None",
            "family_history": "Father with CAD",
            "red_flags": "Exertional chest pain",
            "notes": "Needs cardiology workup"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["cardiology_recommended"], true);
    assert_eq!(body["cardiology"]["is_relevant"], true);
    assert_eq!(body["cardiology"]["chest_pain"], true);
    assert_eq!(body["cardiology"]["known_diagnosis"], "Hypertension");
    assert_eq!(body["cardiology"]["prior_cardiac_workup"], "Echo 2025");
    assert_eq!(body["cardiology"]["notes"], "Needs cardiology workup");
}

#[tokio::test]
async fn case_gastroenterology_subflow_round_trip_works() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-gastroenterology");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, created_body) = json_request(
        &app,
        "POST",
        "/api/v1/cases",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "hauptanfragegrund": "Gastroenterology case"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = Uuid::parse_str(created_body["id"].as_str().expect("created case id")).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/symptome"),
        &pm_bearer,
        Some(json!({
            "items": [{
                "beschreibung": "Abdominal pain after meals",
                "fachrichtung": "gastroenterology"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/gastroenterology"),
        &pm_bearer,
        Some(json!({
            "is_relevant": true,
            "abdominal_pain": true,
            "reflux": true,
            "nausea": false,
            "diarrhea": true,
            "constipation": false,
            "gi_bleeding": false,
            "prior_endoscopy": "Gastroscopy 2024",
            "bowel_habits": "Alternating diarrhea after meals",
            "liver_history": "Mild fatty liver",
            "food_intolerance": "Lactose intolerance suspected",
            "red_flags": "Weight loss and persistent pain",
            "notes": "Needs gastroenterology workup"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["gastroenterology_recommended"], true);
    assert_eq!(body["gastroenterology"]["is_relevant"], true);
    assert_eq!(body["gastroenterology"]["abdominal_pain"], true);
    assert_eq!(body["gastroenterology"]["reflux"], true);
    assert_eq!(
        body["gastroenterology"]["prior_endoscopy"],
        "Gastroscopy 2024"
    );
    assert_eq!(
        body["gastroenterology"]["food_intolerance"],
        "Lactose intolerance suspected"
    );
    assert_eq!(
        body["gastroenterology"]["notes"],
        "Needs gastroenterology workup"
    );
}

#[tokio::test]
async fn case_orthopedics_subflow_round_trip_works() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-orthopedics");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, created_body) = json_request(
        &app,
        "POST",
        "/api/v1/cases",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "hauptanfragegrund": "Orthopedics case"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = Uuid::parse_str(created_body["id"].as_str().expect("created case id")).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/symptome"),
        &pm_bearer,
        Some(json!({
            "items": [{
                "beschreibung": "Knee pain and reduced mobility",
                "fachrichtung": "orthopedics"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/orthopedics"),
        &pm_bearer,
        Some(json!({
            "is_relevant": true,
            "joint_pain": true,
            "back_pain": false,
            "mobility_limitation": true,
            "trauma_history": true,
            "prior_imaging": "MRI knee 2025",
            "assistive_devices": "Brace during long walks",
            "physiotherapy_history": "6 sessions in 2025",
            "pain_triggers": "Stairs and prolonged standing",
            "red_flags": "Night pain after trauma",
            "notes": "Needs orthopedic workup"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["orthopedics_recommended"], true);
    assert_eq!(body["orthopedics"]["is_relevant"], true);
    assert_eq!(body["orthopedics"]["joint_pain"], true);
    assert_eq!(body["orthopedics"]["mobility_limitation"], true);
    assert_eq!(body["orthopedics"]["prior_imaging"], "MRI knee 2025");
    assert_eq!(body["orthopedics"]["notes"], "Needs orthopedic workup");
}

#[tokio::test]
async fn case_neurology_subflow_round_trip_works() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-neurology");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, created_body) = json_request(
        &app,
        "POST",
        "/api/v1/cases",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "hauptanfragegrund": "Neurology case"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = Uuid::parse_str(created_body["id"].as_str().expect("created case id")).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/symptome"),
        &pm_bearer,
        Some(json!({
            "items": [{
                "beschreibung": "Intermittent dizziness and sensory changes",
                "fachrichtung": "neurology"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/neurology"),
        &pm_bearer,
        Some(json!({
            "is_relevant": true,
            "headache": true,
            "dizziness": true,
            "sensory_changes": true,
            "weakness": false,
            "seizure_history": false,
            "gait_balance_issues": true,
            "prior_neuro_imaging": "Brain MRI 2024",
            "prior_neurology_workup": "Outpatient neurology consult",
            "cognitive_changes": "Short episodes of word-finding issues",
            "red_flags": "Progressive imbalance",
            "notes": "Needs neurology workup"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["neurology_recommended"], true);
    assert_eq!(body["neurology"]["is_relevant"], true);
    assert_eq!(body["neurology"]["dizziness"], true);
    assert_eq!(body["neurology"]["gait_balance_issues"], true);
    assert_eq!(body["neurology"]["prior_neuro_imaging"], "Brain MRI 2024");
    assert_eq!(body["neurology"]["notes"], "Needs neurology workup");
}

#[tokio::test]
async fn case_pulmonology_subflow_round_trip_works() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-pulmonology");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, created_body) = json_request(
        &app,
        "POST",
        "/api/v1/cases",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "hauptanfragegrund": "Pulmonology case"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = Uuid::parse_str(created_body["id"].as_str().expect("created case id")).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/symptome"),
        &pm_bearer,
        Some(json!({
            "items": [{
                "beschreibung": "Chronic cough with wheezing",
                "fachrichtung": "pulmonology"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/pulmonology"),
        &pm_bearer,
        Some(json!({
            "is_relevant": true,
            "chronic_cough": true,
            "dyspnea": true,
            "wheezing": true,
            "chest_tightness": false,
            "hemoptysis": false,
            "smoking_history": "15 pack years, stopped 2022",
            "prior_chest_imaging": "Chest CT 2025",
            "inhaler_therapy": "Budesonide/formoterol",
            "sleep_apnea_history": "CPAP since 2024",
            "red_flags": "Night symptoms and exertional dyspnea",
            "notes": "Needs pulmonology workup"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["pulmonology_recommended"], true);
    assert_eq!(body["pulmonology"]["is_relevant"], true);
    assert_eq!(body["pulmonology"]["chronic_cough"], true);
    assert_eq!(body["pulmonology"]["dyspnea"], true);
    assert_eq!(body["pulmonology"]["prior_chest_imaging"], "Chest CT 2025");
    assert_eq!(body["pulmonology"]["notes"], "Needs pulmonology workup");
}

#[tokio::test]
async fn case_urology_subflow_round_trip_works() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-urology");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, created_body) = json_request(
        &app,
        "POST",
        "/api/v1/cases",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "hauptanfragegrund": "Urology case"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = Uuid::parse_str(created_body["id"].as_str().expect("created case id")).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/symptome"),
        &pm_bearer,
        Some(json!({
            "items": [{
                "beschreibung": "Urinary frequency with flank pain",
                "fachrichtung": "urology"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/urology"),
        &pm_bearer,
        Some(json!({
            "is_relevant": true,
            "dysuria": true,
            "hematuria": false,
            "flank_pain": true,
            "urinary_frequency": true,
            "urinary_retention": false,
            "incontinence": false,
            "prior_urology_workup": "Ultrasound 2024",
            "catheter_history": "None",
            "stone_history": "Kidney stone in 2023",
            "red_flags": "Fever with flank pain",
            "notes": "Needs urology workup"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["urology_recommended"], true);
    assert_eq!(body["urology"]["is_relevant"], true);
    assert_eq!(body["urology"]["dysuria"], true);
    assert_eq!(body["urology"]["flank_pain"], true);
    assert_eq!(body["urology"]["stone_history"], "Kidney stone in 2023");
    assert_eq!(body["urology"]["notes"], "Needs urology workup");
}

#[tokio::test]
async fn case_history_exposes_system_uuid_retention_and_append_only_versions() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-history");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, created_body) = json_request(
        &app,
        "POST",
        "/api/v1/cases",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "hauptanfragegrund": "Clinical retention case"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = Uuid::parse_str(created_body["id"].as_str().expect("created case id")).unwrap();
    assert_eq!(created_body["case_uuid"], case_id.to_string());
    assert!(created_body["retention_until"].as_str().is_some());

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/anamnesis"),
        &pm_bearer,
        Some(json!({
            "hauptanfragegrund": "Updated clinical retention case"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["case_uuid"], case_id.to_string());
    assert!(body["retention_until"].as_str().is_some());
    assert!(body["last_clinical_update_at"].as_str().is_some());
    assert!(body["version_count"].as_i64().unwrap_or_default() >= 2);
    assert!(
        body["history"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );

    let (status, history_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}/history?limit=10"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let history = history_body.as_array().expect("history array");
    let overview_entry = history
        .iter()
        .find(|entry| entry["section"] == "overview" && entry["old_value"].is_object())
        .expect("overview history entry with old/new payload");
    assert_eq!(
        overview_entry["old_value"]["hauptanfragegrund"],
        "Clinical retention case"
    );
    assert_eq!(
        overview_entry["new_value"]["hauptanfragegrund"],
        "Updated clinical retention case"
    );

    let version_id = history[0]["id"].as_i64().expect("history row id");
    let update_attempt = sqlx::query("UPDATE case_versions SET section = 'tampered' WHERE id = $1")
        .bind(version_id)
        .execute(&pool)
        .await;
    assert!(update_attempt.is_err(), "case_versions must be immutable");
}

#[tokio::test]
async fn invalid_filter_values_are_rejected() {
    let Some((app, _, _, bearer)) = test_context().await else {
        return;
    };

    let (status, _) =
        json_request(&app, "GET", "/api/v1/orders?phase=bad-phase", &bearer, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = json_request(
        &app,
        "GET",
        "/api/v1/appointments?date_from=2026-99-99",
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn appointments_meta_lists_only_active_interpreter_roles() {
    let Some((app, pool, _, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-meta");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let teamlead_id = seed_user(&pool, &tag, "teamlead_interpreter").await;
    let sales_id = seed_user(&pool, &tag, "sales").await;

    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(teamlead_id)
        .execute(&pool)
        .await
        .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/appointments/meta/interpreters",
        &auth_header_for(pm_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let items = body.as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["id"] == interpreter_id.to_string())
    );
    assert!(
        !items
            .iter()
            .any(|item| item["id"] == teamlead_id.to_string())
    );
    assert!(!items.iter().any(|item| item["id"] == sales_id.to_string()));
}

#[tokio::test]
async fn appointments_report_endpoint_returns_latest_report_state() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-report");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Appointment {tag}"),
        "confirmed",
        "2026-04-21",
    )
    .await;

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": interpreter_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": interpreter_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &interpreter_bearer,
        Some(json!({
            "hours": 2.5,
            "report_text": format!("Report {tag}"),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(body["id"].is_string());

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "report body: {body:?}");
    assert_eq!(body["interpreter_id"], interpreter_id.to_string());
    assert_eq!(body["approval_status"], "pending");
    assert_eq!(body["hours"], "2.5");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report/approve"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["approval_status"], "approved");
}

#[tokio::test]
async fn approved_interpreter_report_auto_creates_order_leistung_from_agency_catalog() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interp-billing-auto");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let order_id = seed_order(
        &pool,
        patient_id,
        pm_id,
        &format!("ORD-INT-{tag}"),
        "intake",
        "active",
        "Interpreter support",
    )
    .await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    deactivate_agency_service_catalog_item(&pool, "interpreter_hours").await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Interpreter billing {tag}"),
        "confirmed",
        "2026-04-21",
    )
    .await;

    sqlx::query(
        "UPDATE appointments
         SET order_id = $2, interpreter_id = $3, interpreter_response = 'accepted'
         WHERE id = $1",
    )
    .bind(appointment_id)
    .bind(order_id)
    .bind(interpreter_id)
    .execute(&pool)
    .await
    .unwrap();

    let agency_service_id = seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "interpreter_hours",
        "Interpreter hours",
        "2026-01-01",
    )
    .await;

    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &interpreter_bearer,
        Some(json!({
            "hours": 2.5,
            "report_text": format!("Interpreter completed support for {tag}"),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let report_id = body["id"].as_str().unwrap().to_string();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    // The reviewer's note is kept with an approval, not only with a rejection.
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report/approve"),
        &pm_bearer,
        Some(json!({ "notes": "  Hours checked against the clinic sheet  " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["approval_status"], "approved");
    assert_eq!(body["notes"], "Hours checked against the clinic sheet");
    assert_eq!(body["billing_sync_status"], "synced");
    assert_eq!(body["billing_service_key"], "interpreter_hours");
    let billing_leistung_id = body["billing_leistung_id"]
        .as_str()
        .expect("billing leistung id");

    let (status, order_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let leistungen = order_body["leistungen"]
        .as_array()
        .expect("leistungen array");
    assert_eq!(leistungen.len(), 1);
    assert_eq!(leistungen[0]["id"], billing_leistung_id);
    assert_eq!(leistungen[0]["status"], "approved");
    assert_eq!(leistungen[0]["quantity"], "2.5");
    assert_eq!(leistungen[0]["source_interpreter_report_id"], report_id);
    assert_eq!(leistungen[0]["agency_service_key"], "interpreter_hours");
    assert_eq!(leistungen[0]["agency_service_name"], "Interpreter hours");
    assert_eq!(
        leistungen[0]["agency_service_id"],
        agency_service_id.to_string()
    );
    // The billing line references the report instead of copying its text.
    let report_text = format!("Interpreter completed support for {tag}");
    let notes = leistungen[0]["notes"].as_str().unwrap_or_default();
    assert!(notes.contains(&format!("Bericht: {report_id}")), "{notes}");
    assert!(notes.contains("Stunden: 2,5"), "{notes}");
    assert!(!notes.contains(&report_text), "{notes}");

    // A line written before the change still stores the copied text. Billing
    // (no medical view) reads and searches it without the text; roles with
    // medical access keep the history as stored.
    sqlx::query(
        "UPDATE order_leistungen SET notes = notes || E'\\nReport: ' || $2 WHERE id = $1::uuid",
    )
    .bind(billing_leistung_id)
    .bind(&report_text)
    .execute(&pool)
    .await
    .unwrap();
    let billing_id = seed_user(&pool, &format!("{tag}-billing"), "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    let (status, billing_order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{billing_order}");
    assert!(
        !billing_order.to_string().contains(&report_text),
        "{billing_order}"
    );
    assert!(
        billing_order["leistungen"][0]["notes"]
            .as_str()
            .unwrap_or_default()
            .contains(&format!("Bericht: {report_id}")),
        "{billing_order}"
    );
    let (status, billing_lines) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{billing_lines}");
    assert!(
        !billing_lines.to_string().contains(&report_text),
        "{billing_lines}"
    );
    let (status, billing_search) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders?search=completed%20support%20for%20{tag}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{billing_search}");
    assert!(
        !billing_search.to_string().contains(&order_id.to_string()),
        "{billing_search}"
    );
    let (status, ceo_order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ceo_order}");
    assert!(
        ceo_order["leistungen"][0]["notes"]
            .as_str()
            .unwrap_or_default()
            .contains(&report_text),
        "{ceo_order}"
    );
}

struct InterpreterReportFixture<'a> {
    app: &'a axum::Router,
    pool: &'a PgPool,
    order_id: Uuid,
    patient_id: Uuid,
    provider_id: Uuid,
    doctor_id: Uuid,
    pm_id: Uuid,
    interpreter_id: Uuid,
}

impl InterpreterReportFixture<'_> {
    /// Books a confirmed appointment on the order, lets the interpreter report
    /// `hours` and the patient manager approve it. Returns the report id.
    async fn approved_report(&self, date: &str, hours: f64) -> String {
        let appointment_id = seed_appointment(
            self.pool,
            self.patient_id,
            self.provider_id,
            self.doctor_id,
            self.pm_id,
            &format!("Interpreter visit {date}"),
            "confirmed",
            date,
        )
        .await;
        sqlx::query(
            "UPDATE appointments
             SET order_id = $2, interpreter_id = $3, interpreter_response = 'accepted'
             WHERE id = $1",
        )
        .bind(appointment_id)
        .bind(self.order_id)
        .bind(self.interpreter_id)
        .execute(self.pool)
        .await
        .unwrap();
        let (status, body) = json_request(
            self.app,
            "POST",
            &format!("/api/v1/appointments/{appointment_id}/report"),
            &auth_header_for(self.interpreter_id, "interpreter"),
            Some(json!({ "hours": hours, "report_text": format!("Support on {date}") })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let report_id = body["id"].as_str().unwrap().to_string();
        let (status, body) = json_request(
            self.app,
            "POST",
            &format!("/api/v1/appointments/{appointment_id}/report/approve"),
            &auth_header_for(self.pm_id, "patient_manager"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["billing_sync_deferred"], false, "{body}");
        report_id
    }
}

async fn seed_planned_order_service(
    pool: &PgPool,
    order_id: Uuid,
    patient_id: Uuid,
    agency_service_id: Option<Uuid>,
    description: &str,
    quantity: &str,
    created_days_ago: i32,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, description, quantity, unit_price, vat_rate,
                status, agency_service_id, created_at
           ) VALUES (
                $1, $2, $3, $4::numeric, 60, 19,
                'planned', $5, now() - make_interval(days => $6)
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(description)
    .bind(quantity)
    .bind(agency_service_id)
    .bind(created_days_ago)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn order_service_state(pool: &PgPool, leistung_id: Uuid) -> (String, String, Option<Uuid>) {
    let row = sqlx::query(
        "SELECT status, quantity::text AS quantity, source_interpreter_report_id
         FROM order_leistungen WHERE id = $1",
    )
    .bind(leistung_id)
    .fetch_one(pool)
    .await
    .unwrap();
    (
        row.get("status"),
        row.get("quantity"),
        row.get("source_interpreter_report_id"),
    )
}

/// QA 2026-11-01 (R3 BUG-1, double billing): a free-text interpreter line on an
/// issued invoice already billed the hours, like a catalog line: the report
/// draws its hours from that line and adds nothing up to its quantity. The
/// line is a pool several reports draw from, so it names no single report.
#[tokio::test]
async fn interpreter_report_on_an_invoiced_free_text_line_adds_no_second_line() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interp-billing-free-text");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let order_id = seed_order(
        &pool,
        patient_id,
        pm_id,
        &format!("ORD-FREE-{tag}"),
        "execution",
        "active",
        "Interpreter support",
    )
    .await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "interpreter_hours",
        "Interpreter hours",
        "2026-01-01",
    )
    .await;
    let free_text = seed_planned_order_service(
        &pool,
        order_id,
        patient_id,
        None,
        "Interpreter hours",
        "4",
        2,
    )
    .await;
    // Invoiced ahead of the work: a line delivered by hand is work of its own.
    sqlx::query("UPDATE order_leistungen SET status = 'invoiced' WHERE id = $1")
        .bind(free_text)
        .execute(&pool)
        .await
        .unwrap();

    let fixture = InterpreterReportFixture {
        app: &app,
        pool: &pool,
        order_id,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        interpreter_id,
    };
    let report = fixture.approved_report("2026-04-21", 3.0).await;
    let (status, quantity, linked) = order_service_state(&pool, free_text).await;
    assert_eq!(status, "invoiced");
    assert_eq!(quantity.parse::<f64>().unwrap(), 4.0);
    assert_eq!(linked, None);
    let consumed: Vec<(Uuid, String)> = sqlx::query_as(
        r#"SELECT order_leistung_id, consumed_hours::text
           FROM interpreter_report_invoiced_line_consumptions
           WHERE report_id = $1::uuid"#,
    )
    .bind(&report)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(consumed.len(), 1, "{consumed:?}");
    assert_eq!(consumed[0].0, free_text);
    assert_eq!(consumed[0].1.parse::<f64>().unwrap(), 3.0);
    let lines: i64 =
        sqlx::query_scalar("SELECT count(*) FROM order_leistungen WHERE order_id = $1")
            .bind(order_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(lines, 1);
}

/// Seeds an order with one planned 5 h interpreter line whose catalog row
/// carries `interpreter_hours` but whose key snapshot is an old generated key
/// (DEV/PROD 2026-12-10). Returns the order, the planned line and the fixture
/// ids (patient, provider, doctor, PM, interpreter).
async fn seed_order_with_old_keyed_interpreter_line(
    pool: &PgPool,
    admin_id: Uuid,
    tag: &str,
) -> (Uuid, Uuid, [Uuid; 5]) {
    let patient_id = seed_patient(pool, admin_id, tag).await;
    let provider_id = seed_provider(pool, tag).await;
    let doctor_id = seed_doctor(pool, provider_id, tag).await;
    let pm_id = seed_user(pool, tag, "patient_manager").await;
    let interpreter_id = seed_user(pool, tag, "interpreter").await;
    let order_id = seed_order(
        pool,
        patient_id,
        pm_id,
        &format!("ORD-OLDKEY-{tag}"),
        "execution",
        "active",
        "Interpreter support",
    )
    .await;
    seed_patient_assignment(pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(pool, patient_id, interpreter_id, admin_id).await;
    let interpreter_service_id = seed_agency_service_catalog_item(
        pool,
        admin_id,
        "interpreter_hours",
        "Interpreter hours",
        "2026-01-01",
    )
    .await;
    let planned = seed_planned_order_service(
        pool,
        order_id,
        patient_id,
        Some(interpreter_service_id),
        "Dolmetscher-/Betreuungsleistungen pro 1 Stunde",
        "5",
        2,
    )
    .await;
    sqlx::query(
        "UPDATE order_leistungen SET agency_service_key_snapshot = 'old_generated_key_x'
         WHERE id = $1",
    )
    .bind(planned)
    .execute(pool)
    .await
    .unwrap();
    (
        order_id,
        planned,
        [patient_id, provider_id, doctor_id, pm_id, interpreter_id],
    )
}

/// Owner 2026-12-10: the planned hourly line kept an old generated key snapshot
/// while its catalog row now carries `interpreter_hours`. A 2 h report on the
/// 5 h planned line still bills that line (2 h approved at the planned 60 €,
/// 3 h stay planned on a new line) and adds no line at the 95 € catalog price.
#[tokio::test]
async fn interpreter_report_bills_a_planned_line_with_an_old_key_snapshot() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("interp-old-key");
    let (order_id, planned, [patient_id, provider_id, doctor_id, pm_id, interpreter_id]) =
        seed_order_with_old_keyed_interpreter_line(&pool, admin_id, &tag).await;
    let fixture = InterpreterReportFixture {
        app: &app,
        pool: &pool,
        order_id,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        interpreter_id,
    };

    let report = fixture.approved_report("2026-04-21", 2.0).await;
    let (status, quantity, linked) = order_service_state(&pool, planned).await;
    assert_eq!(status, "approved");
    assert_eq!(quantity.parse::<f64>().unwrap(), 2.0);
    assert_eq!(linked.map(|id| id.to_string()), Some(report));
    let rest: (String, String, String, Option<String>) = sqlx::query_as(
        "SELECT status, quantity::text, unit_price::text, agency_service_key_snapshot
         FROM order_leistungen WHERE order_id = $1 AND id <> $2",
    )
    .bind(order_id)
    .bind(planned)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rest.0, "planned");
    assert_eq!(rest.1.parse::<f64>().unwrap(), 3.0);
    assert_eq!(rest.2.parse::<f64>().unwrap(), 60.0);
    assert_eq!(rest.3.as_deref(), Some("old_generated_key_x"));

    let lines: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, status, unit_price::text FROM order_leistungen WHERE order_id = $1",
    )
    .bind(order_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(lines.len(), 2, "planned rest + visit line only: {lines:?}");
    assert!(
        lines
            .iter()
            .all(|(_, _, price)| price.parse::<f64>().unwrap() == 60.0),
        "no line at the catalog price: {lines:?}"
    );
}

/// A storno of the planned rest leaves the visit's approved hours alone: the
/// rest is not split from the visit's line.
#[tokio::test]
async fn cancelling_the_planned_interpreter_rest_keeps_the_approved_report_line() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("interp-old-key-storno");
    let (order_id, planned, [patient_id, provider_id, doctor_id, pm_id, interpreter_id]) =
        seed_order_with_old_keyed_interpreter_line(&pool, admin_id, &tag).await;
    let fixture = InterpreterReportFixture {
        app: &app,
        pool: &pool,
        order_id,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        interpreter_id,
    };
    let report = fixture.approved_report("2026-04-21", 2.0).await;
    let visit = planned;
    let rest: Uuid = sqlx::query_scalar(
        "SELECT id FROM order_leistungen WHERE order_id = $1 AND status = 'planned'",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{rest}/cancel"),
        &auth_header_for(pm_id, "patient_manager"),
        Some(json!({ "reason": "Remaining interpreter hours not needed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "cancelled");
    assert_eq!(order_service_state(&pool, rest).await.0, "cancelled");
    let (status, quantity, linked) = order_service_state(&pool, visit).await;
    assert_eq!(status, "approved");
    assert_eq!(quantity.parse::<f64>().unwrap(), 2.0);
    assert_eq!(linked.map(|id| id.to_string()), Some(report));
}

/// An approved interpreter report consumes the order's planned interpreter
/// line instead of adding a second one: the quote and invoice show the actual
/// hours once. With fewer hours than planned the rest stays planned on a new
/// line for the next visits (owner 2026-12-10). Only when no planned
/// interpreter line is left is a new line created.
#[tokio::test]
async fn approved_interpreter_report_consumes_the_planned_interpreter_line() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interp-billing-planned");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let order_id = seed_order(
        &pool,
        patient_id,
        pm_id,
        &format!("ORD-PLAN-{tag}"),
        "execution",
        "active",
        "Interpreter support",
    )
    .await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    let interpreter_service_id = seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "interpreter_hours",
        "Interpreter hours",
        "2026-01-01",
    )
    .await;
    let organisation_service_id = seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "treatment_organization",
        "Organisation der Behandlung",
        "2026-01-01",
    )
    .await;

    let first_planned = seed_planned_order_service(
        &pool,
        order_id,
        patient_id,
        Some(interpreter_service_id),
        "Dolmetscher-/Betreuungsleistung",
        "4",
        2,
    )
    .await;
    let second_planned = seed_planned_order_service(
        &pool,
        order_id,
        patient_id,
        Some(interpreter_service_id),
        "Dolmetscher-/Betreuungsleistung",
        "3",
        1,
    )
    .await;
    let other_planned = seed_planned_order_service(
        &pool,
        order_id,
        patient_id,
        Some(organisation_service_id),
        "Organisation der Behandlung",
        "1",
        3,
    )
    .await;

    let fixture = InterpreterReportFixture {
        app: &app,
        pool: &pool,
        order_id,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        interpreter_id,
    };

    // 4 h planned, 2.5 h reported: the oldest planned line becomes 2.5 h
    // approved, the 1.5 h rest stays planned on a new line.
    let first_report = fixture.approved_report("2026-04-21", 2.5).await;
    let (status, quantity, report) = order_service_state(&pool, first_planned).await;
    assert_eq!(status, "approved");
    assert_eq!(quantity.parse::<f64>().unwrap(), 2.5);
    assert_eq!(report.map(|id| id.to_string()), Some(first_report.clone()));
    let first_rest: (Uuid, String) = sqlx::query_as(
        "SELECT id, quantity::text FROM order_leistungen
         WHERE order_id = $1 AND status = 'planned' AND id NOT IN ($2, $3, $4)",
    )
    .bind(order_id)
    .bind(first_planned)
    .bind(second_planned)
    .bind(other_planned)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(first_rest.1.parse::<f64>().unwrap(), 1.5);
    assert_eq!(
        order_service_state(&pool, second_planned).await.0,
        "planned"
    );
    assert_eq!(order_service_state(&pool, other_planned).await.0, "planned");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let interpreter_lines = body["leistungen"]
        .as_array()
        .expect("leistungen")
        .iter()
        .filter(|line| line["agency_service_key"] == "interpreter_hours")
        .collect::<Vec<_>>();
    assert_eq!(
        interpreter_lines.len(),
        3,
        "visit, its planned rest, next planned"
    );
    let consumed = interpreter_lines
        .iter()
        .find(|line| line["id"] == first_planned.to_string())
        .expect("consumed line");
    assert_eq!(consumed["source_interpreter_report_id"], first_report);
    assert!(
        consumed["notes"]
            .as_str()
            .unwrap_or_default()
            .contains("Geplante Leistung (4 Std.)"),
        "{consumed}"
    );

    // The next report consumes the oldest planned line: the 1.5 h rest.
    let second_report = fixture.approved_report("2026-04-22", 1.5).await;
    let (status, quantity, report) = order_service_state(&pool, first_rest.0).await;
    assert_eq!(status, "approved");
    assert_eq!(quantity.parse::<f64>().unwrap(), 1.5);
    assert_eq!(report.map(|id| id.to_string()), Some(second_report));

    // Then the next planned line: 3 h become 3 h approved.
    let third_report = fixture.approved_report("2026-04-23", 3.0).await;
    let (status, quantity, report) = order_service_state(&pool, second_planned).await;
    assert_eq!(status, "approved");
    assert_eq!(quantity.parse::<f64>().unwrap(), 3.0);
    assert_eq!(report.map(|id| id.to_string()), Some(third_report));

    // No planned interpreter line left: a new approved line is created.
    let fourth_report = fixture.approved_report("2026-04-24", 1.0).await;
    let created: (Uuid, String, String) = sqlx::query_as(
        "SELECT id, status, quantity::text FROM order_leistungen
         WHERE source_interpreter_report_id::text = $1",
    )
    .bind(&fourth_report)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(created.0 != first_planned && created.0 != second_planned && created.0 != first_rest.0);
    assert_eq!(created.1, "approved");
    assert_eq!(created.2.parse::<f64>().unwrap(), 1.0);
    assert_eq!(order_service_state(&pool, other_planned).await.0, "planned");

    // The scheduler finds nothing left to bill and never duplicates a line.
    let state = AppState::new(
        pool.clone(),
        TEST_SECRET,
        SettingsCache::new(TokenSettings::default()),
    );
    let rerun = gmed_server::routes::appointments::run_interpreter_report_billing_sync_once(&state)
        .await
        .unwrap();
    assert_eq!(rerun.leistungen_created, 0);
    assert_eq!(rerun.planned_lines_consumed, 0);
    let (lines, interpreter_hours): (i64, String) = sqlx::query_as(
        r#"SELECT count(*), COALESCE(sum(quantity) FILTER (
                    WHERE agency_service_key_snapshot = 'interpreter_hours'), 0)::text
           FROM order_leistungen WHERE order_id = $1"#,
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    // first_planned, its rest, second_planned, the extra visit, other.
    assert_eq!(lines, 5);
    assert_eq!(interpreter_hours.parse::<f64>().unwrap(), 8.0);

    support::wait_until("planned interpreter line consumption audit", || async {
        sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM audit_log
                   WHERE action = 'consume_planned_interpreter_order_leistung'
                     AND entity_id = $1
                     AND context->>'order_leistung_id' = $2
                     AND context->>'planned_quantity' = '4')"#,
        )
        .bind(order_id)
        .bind(first_planned.to_string())
        .fetch_one(&pool)
        .await
        .unwrap()
    })
    .await;
}

/// QA3 C S1-2: a delivered interpreter line is an earlier visit. A new report
/// never overwrites its hours: it adds its own line on the order tariff
/// (discount and tax profile of the order's interpreter line).
#[tokio::test]
async fn approved_interpreter_report_keeps_a_delivered_line_and_adds_its_own() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interp-billing-delivered");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let order_id = seed_order(
        &pool,
        patient_id,
        pm_id,
        &format!("ORD-DELIV-{tag}"),
        "execution",
        "active",
        "Interpreter support",
    )
    .await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    let interpreter_service_id = seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "interpreter_hours",
        "Interpreter hours",
        "2026-01-01",
    )
    .await;
    let delivered = seed_planned_order_service(
        &pool,
        order_id,
        patient_id,
        Some(interpreter_service_id),
        "Dolmetscher-/Betreuungsleistung",
        "2",
        2,
    )
    .await;
    sqlx::query(
        "UPDATE order_leistungen
         SET status = 'delivered', delivered_at = now() - interval '1 day', discount_percent = 15
         WHERE id = $1",
    )
    .bind(delivered)
    .execute(&pool)
    .await
    .unwrap();
    let (delivered_profile,): (Option<Uuid>,) =
        sqlx::query_as("SELECT tax_profile_id FROM order_leistungen WHERE id = $1")
            .bind(delivered)
            .fetch_one(&pool)
            .await
            .unwrap();

    let fixture = InterpreterReportFixture {
        app: &app,
        pool: &pool,
        order_id,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        interpreter_id,
    };
    let report = fixture.approved_report("2026-04-21", 2.5).await;

    let (status, quantity, linked) = order_service_state(&pool, delivered).await;
    assert_eq!(status, "delivered");
    assert_eq!(
        quantity.parse::<f64>().unwrap(),
        2.0,
        "delivered hours stay"
    );
    assert_eq!(linked, None);

    let created: (Uuid, String, String, String, Option<Uuid>) = sqlx::query_as(
        "SELECT id, status, quantity::text, discount_percent::text, tax_profile_id
         FROM order_leistungen WHERE source_interpreter_report_id::text = $1",
    )
    .bind(&report)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_ne!(created.0, delivered);
    assert_eq!(created.1, "approved");
    assert_eq!(created.2.parse::<f64>().unwrap(), 2.5);
    assert_eq!(
        created.3.parse::<f64>().unwrap(),
        15.0,
        "order tariff discount"
    );
    assert_eq!(created.4, delivered_profile, "order tariff tax profile");

    let interpreter_hours: String = sqlx::query_scalar(
        r#"SELECT COALESCE(sum(quantity), 0)::text FROM order_leistungen
           WHERE order_id = $1 AND agency_service_id = $2"#,
    )
    .bind(order_id)
    .bind(interpreter_service_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(interpreter_hours.parse::<f64>().unwrap(), 4.5);
}

/// Owner 2026-11-13 (release QA D-02): approved interpreter hours below the
/// plan only lower the amount, so the signed estimate stays current; hours
/// above the plan raise it, and the estimate is outdated.
#[tokio::test]
async fn approved_interpreter_hours_outdate_the_signed_estimate_only_above_the_plan() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interp-estimate-stale");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    let interpreter_service_id = seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "interpreter_hours",
        "Interpreter hours",
        "2026-01-01",
    )
    .await;

    // An order with 4 planned hours at 60 € and an accepted quote for them;
    // the interpreter reports `hours`, the PM approves. Returns the order's
    // outdated-estimate gate.
    let outdated_after_report = |suffix: &'static str, date: &'static str, hours: f64| {
        let app = app.clone();
        let pool = pool.clone();
        let bearer = bearer.clone();
        let tag = tag.clone();
        async move {
            let order_id = seed_order(
                &pool,
                patient_id,
                pm_id,
                &format!("ORD-KV-{suffix}-{tag}"),
                "execution",
                "active",
                "Interpreter support",
            )
            .await;
            let planned = seed_planned_order_service(
                &pool,
                order_id,
                patient_id,
                Some(interpreter_service_id),
                "Dolmetscher-/Betreuungsleistung",
                "4",
                1,
            )
            .await;
            sqlx::query(
                r#"INSERT INTO quotes (
                        order_id, quote_number, total_net, total_vat, total_gross,
                        status, line_items, created_by
                   )
                   SELECT $1, $2, 240, 45.60, 285.60, 'accepted',
                          jsonb_agg(jsonb_build_object(
                              'source_order_leistung_id', ol.id,
                              'description', ol.description,
                              'quantity', ol.quantity,
                              'unit_price', ol.unit_price,
                              'vat_rate', ol.vat_rate)),
                          $3
                   FROM order_leistungen ol
                   WHERE ol.order_id = $1"#,
            )
            .bind(order_id)
            .bind(format!("KV-{suffix}-{tag}"))
            .bind(admin_id)
            .execute(&pool)
            .await
            .unwrap();
            let gate = || {
                let app = app.clone();
                let bearer = bearer.clone();
                async move {
                    let (status, body) = json_request(
                        &app,
                        "GET",
                        &format!("/api/v1/orders/{order_id}"),
                        &bearer,
                        None,
                    )
                    .await;
                    assert_eq!(status, StatusCode::OK, "{body}");
                    body["process_gates"]["estimate_outdated"].clone()
                }
            };
            assert!(gate().await.is_null(), "the quote matches the plan");

            let fixture = InterpreterReportFixture {
                app: &app,
                pool: &pool,
                order_id,
                patient_id,
                provider_id,
                doctor_id,
                pm_id,
                interpreter_id,
            };
            fixture.approved_report(date, hours).await;
            let (status, quantity, _) = order_service_state(&pool, planned).await;
            assert_eq!(status, "approved");
            assert_eq!(quantity.parse::<f64>().unwrap(), hours);
            gate().await
        }
    };

    // 1,5 h instead of the planned 4 h: the estimate stays current.
    let below = outdated_after_report("below", "2026-04-21", 1.5).await;
    assert!(below.is_null(), "{below}");

    // 5 h instead of 4 h: the client has not signed for the extra hour.
    let above = outdated_after_report("above", "2026-04-22", 5.0).await;
    assert_eq!(above["reasons"], json!(["lines"]), "{above}");
}

/// Staff with `orders.edit` can cancel a planned line (e.g. the rest of an
/// interpreter block) and, since 2026-09-29, an approved line no released
/// invoice bills; the reason is kept and audited.
#[tokio::test]
async fn staff_cancel_order_services_with_a_reason() {
    let Some((app, pool, admin_id, _bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("order-service-cancel");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let other_pm_id = seed_user(&pool, &format!("{tag}-other"), "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let order_id = seed_order(
        &pool,
        patient_id,
        pm_id,
        &format!("ORD-CANCEL-{tag}"),
        "execution",
        "active",
        "Interpreter support",
    )
    .await;
    let planned =
        seed_planned_order_service(&pool, order_id, patient_id, None, "Rest block", "1.5", 1).await;
    let approved =
        seed_planned_order_service(&pool, order_id, patient_id, None, "Delivered", "1", 2).await;
    sqlx::query(
        "UPDATE order_leistungen SET status = 'approved', delivered_at = now(), approved_at = now() WHERE id = $1",
    )
    .bind(approved)
    .execute(&pool)
    .await
    .unwrap();
    let pm = auth_header_for(pm_id, "patient_manager");
    let path = format!("/api/v1/orders/{order_id}/leistungen/{planned}/cancel");
    let reason = "Interpreter needed fewer hours than planned";

    let (status, body) =
        json_request(&app, "POST", &path, &pm, Some(json!({ "reason": " " }))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &path,
        &auth_header_for(concierge_id, "concierge"),
        Some(json!({ "reason": reason })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "concierge lacks orders.edit: {body}"
    );
    let (status, body) = json_request(
        &app,
        "POST",
        &path,
        &auth_header_for(other_pm_id, "patient_manager"),
        Some(json!({ "reason": reason })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "unassigned manager: {body}");

    let (status, body) =
        json_request(&app, "POST", &path, &pm, Some(json!({ "reason": reason }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "cancelled");
    assert_eq!(body["cancellation_reason"], reason);
    assert_eq!(body["cancelled_by"], pm_id.to_string());
    assert!(body["cancelled_at"].is_string());

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let line = detail["leistungen"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["id"] == planned.to_string())
        .expect("cancelled line stays visible");
    assert_eq!(line["status"], "cancelled");
    assert_eq!(line["cancellation_reason"], reason);
    let unsettled: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM order_leistungen WHERE order_id = $1 AND status IN ('planned', 'delivered')",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(unsettled, 0, "a cancelled line no longer blocks completion");

    let (status, body) =
        json_request(&app, "POST", &path, &pm, Some(json!({ "reason": reason }))).await;
    assert_eq!(status, StatusCode::CONFLICT, "already cancelled: {body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{approved}/cancel"),
        &pm,
        Some(json!({ "reason": reason })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "approved line: {body}");
    assert_eq!(body["previous_status"], "approved");
    assert_eq!(order_service_state(&pool, approved).await.0, "cancelled");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/orders/{order_id}/leistungen/{}/cancel",
            Uuid::new_v4()
        ),
        &pm,
        Some(json!({ "reason": reason })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    support::wait_until("order service cancellation audit", || async {
        sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM audit_log
                   WHERE action = 'cancel_order_service'
                     AND entity_type = 'order_leistung'
                     AND entity_id = $1
                     AND context->>'reason' = $2)"#,
        )
        .bind(planned)
        .bind(reason)
        .fetch_one(&pool)
        .await
        .unwrap()
    })
    .await;
}

#[tokio::test]
async fn completed_medical_appointment_auto_creates_order_leistung_from_agency_catalog() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("medical-billing-auto");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let order_id = seed_order(
        &pool,
        patient_id,
        pm_id,
        &format!("ORD-MED-{tag}"),
        "execution",
        "active",
        "Treatment coordination",
    )
    .await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Medical billing {tag}"),
        "confirmed",
        "2026-04-24",
    )
    .await;

    sqlx::query("UPDATE appointments SET order_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();

    let agency_service_id = seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "treatment_organization",
        "Organisation der Behandlung",
        "2026-01-01",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, order_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let leistungen = order_body["leistungen"]
        .as_array()
        .expect("leistungen array after completion");
    assert_eq!(leistungen.len(), 1);
    assert_eq!(leistungen[0]["description"], "Organisation der Behandlung");
    assert_eq!(leistungen[0]["status"], "delivered");
    assert_eq!(leistungen[0]["quantity"], "1");
    assert_eq!(leistungen[0]["provider_id"], provider_id.to_string());
    assert_eq!(leistungen[0]["doctor_id"], doctor_id.to_string());
    assert_eq!(
        leistungen[0]["source_medical_appointment_id"],
        appointment_id.to_string()
    );
    assert_eq!(
        leistungen[0]["agency_service_key"],
        "treatment_organization"
    );
    assert_eq!(
        leistungen[0]["agency_service_name"],
        "Organisation der Behandlung"
    );
    assert_eq!(
        leistungen[0]["agency_service_id"],
        agency_service_id.to_string()
    );
    let auto_notes = leistungen[0]["notes"].as_str().unwrap_or_default();
    assert!(
        auto_notes.contains("Automatisch aus dem abgeschlossenen medizinischen Termin erstellt"),
        "{auto_notes}"
    );
    // Readable notes: the appointment stays linked by reference, the notes
    // show no raw IDs, catalog keys or ISO dates.
    assert!(
        !auto_notes.contains(&appointment_id.to_string()),
        "{auto_notes}"
    );
    assert!(!auto_notes.contains("Katalogschlüssel"), "{auto_notes}");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, leistungen_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let leistungen = leistungen_body
        .as_array()
        .expect("leistungen array on second fetch");
    assert_eq!(leistungen.len(), 1);
    assert_eq!(
        leistungen[0]["source_medical_appointment_id"],
        appointment_id.to_string()
    );
}

/// QA3 C S2-4: «Добавить в смету» at a visit adds a planned line linked to the
/// appointment. Completing the visit delivers that line; no second
/// «Organisation der Behandlung» comes on top.
#[tokio::test]
async fn a_line_added_for_a_visit_is_delivered_by_its_completion_without_a_duplicate() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("medical-billing-linked");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let order_id = seed_order(
        &pool,
        patient_id,
        pm_id,
        &format!("ORD-LINK-{tag}"),
        "execution",
        "active",
        "Treatment coordination",
    )
    .await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Linked visit {tag}"),
        "confirmed",
        "2026-04-24",
    )
    .await;
    sqlx::query("UPDATE appointments SET order_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "treatment_organization",
        "Organisation der Behandlung",
        "2026-01-01",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    // Even a line staff typed by hand belongs to the visit once it is linked.
    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Begleitung zum Termin",
            "quantity": 1,
            "unit_price": 550,
            "vat_rate": 19,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "source_medical_appointment_id": appointment_id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let line_id = created["id"].as_str().unwrap().to_string();

    // A second line for the same visit is refused.
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Begleitung zum Termin",
            "quantity": 1,
            "unit_price": 550,
            "vat_rate": 19,
            "source_medical_appointment_id": appointment_id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, leistungen) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let leistungen = leistungen.as_array().expect("leistungen");
    assert_eq!(leistungen.len(), 1, "{leistungen:?}");
    assert_eq!(leistungen[0]["id"], line_id);
    assert_eq!(leistungen[0]["status"], "delivered");
    assert_eq!(
        leistungen[0]["source_medical_appointment_id"],
        appointment_id.to_string()
    );
}

#[tokio::test]
async fn completed_medical_appointment_consumes_the_planned_treatment_organization_line() {
    let Some((app, pool, admin_id, _bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("medical-billing-planned");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let order_id = seed_order(
        &pool,
        patient_id,
        pm_id,
        &format!("ORD-MEDP-{tag}"),
        "execution",
        "active",
        "Treatment coordination",
    )
    .await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let agency_service_id = seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "treatment_organization",
        "Organisation der Behandlung",
        "2026-01-01",
    )
    .await;
    // The quote planned one treatment organisation and, separately, a block of
    // three for later visits; an unrelated planned line must stay untouched.
    let planned_single = seed_planned_order_service(
        &pool,
        order_id,
        patient_id,
        Some(agency_service_id),
        "Organisation der Behandlung",
        "1",
        2,
    )
    .await;
    let planned_block = seed_planned_order_service(
        &pool,
        order_id,
        patient_id,
        Some(agency_service_id),
        "Organisation der Behandlung (Folgetermine)",
        "3",
        1,
    )
    .await;
    let unrelated = seed_planned_order_service(
        &pool,
        order_id,
        patient_id,
        None,
        "Airport transfer",
        "1",
        3,
    )
    .await;

    let mut appointment_ids = Vec::new();
    for (suffix, date) in [
        ("first", "2026-04-23"),
        ("second", "2026-04-24"),
        ("third", "2026-04-25"),
        ("fourth", "2026-04-26"),
    ] {
        let appointment_id = seed_appointment(
            &pool,
            patient_id,
            provider_id,
            doctor_id,
            pm_id,
            &format!("Medical planned {suffix} {tag}"),
            "confirmed",
            date,
        )
        .await;
        sqlx::query("UPDATE appointments SET order_id = $2 WHERE id = $1")
            .bind(appointment_id)
            .bind(order_id)
            .execute(&pool)
            .await
            .unwrap();
        appointment_ids.push(appointment_id);
    }

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{}/status", appointment_ids[0]),
        &pm_bearer,
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The planned single line is delivered by the appointment; nothing is added.
    let consumed = sqlx::query(
        r#"SELECT status, quantity::text AS quantity, source_medical_appointment_id,
                  provider_id, doctor_id, notes
           FROM order_leistungen WHERE id = $1"#,
    )
    .bind(planned_single)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(consumed.get::<String, _>("status"), "delivered");
    assert_eq!(consumed.get::<String, _>("quantity"), "1");
    assert_eq!(
        consumed.get::<Option<Uuid>, _>("source_medical_appointment_id"),
        Some(appointment_ids[0])
    );
    assert_eq!(
        consumed.get::<Option<Uuid>, _>("provider_id"),
        Some(provider_id)
    );
    assert_eq!(
        consumed.get::<Option<Uuid>, _>("doctor_id"),
        Some(doctor_id)
    );
    let consumed_notes = consumed
        .get::<Option<String>, _>("notes")
        .unwrap_or_default();
    assert!(
        consumed_notes
            .contains("Geplante Leistung durch den abgeschlossenen medizinischen Termin erbracht"),
        "{consumed_notes}"
    );
    // The appointment stays linked by reference; the notes are readable text.
    assert!(
        !consumed_notes.contains(&appointment_ids[0].to_string()),
        "{consumed_notes}"
    );
    let line_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM order_leistungen WHERE order_id = $1")
            .bind(order_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(line_count, 3);
    support::wait_until("planned medical line consumption audit", || async {
        sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM audit_log
                   WHERE action = 'consume_planned_medical_order_leistung'
                     AND entity_id = $1
                     AND context->>'order_leistung_id' = $2)"#,
        )
        .bind(order_id)
        .bind(planned_single.to_string())
        .fetch_one(&pool)
        .await
        .unwrap()
    })
    .await;

    // The next appointments each deliver one unit of the planned block of
    // three: the block keeps the remaining units, the delivered unit gets a
    // line of its own with the block's terms; the last unit is the block.
    let complete = |appointment_id: Uuid| {
        let app = app.clone();
        let pm_bearer = pm_bearer.clone();
        async move {
            let (status, _) = json_request(
                &app,
                "POST",
                &format!("/api/v1/appointments/{appointment_id}/status"),
                &pm_bearer,
                Some(json!({ "status": "completed" })),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
        }
    };
    complete(appointment_ids[1]).await;
    let (block_status, block_quantity, _) = order_service_state(&pool, planned_block).await;
    assert_eq!(block_status, "planned");
    assert_eq!(block_quantity, "2");
    let (unrelated_status, _, _) = order_service_state(&pool, unrelated).await;
    assert_eq!(unrelated_status, "planned");
    let split = sqlx::query(
        r#"SELECT id, status, quantity::text AS quantity, unit_price::text AS unit_price,
                  agency_service_id, description, provider_id
           FROM order_leistungen
           WHERE order_id = $1 AND source_medical_appointment_id = $2"#,
    )
    .bind(order_id)
    .bind(appointment_ids[1])
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(split.len(), 1);
    assert_eq!(split[0].get::<String, _>("status"), "delivered");
    assert_eq!(split[0].get::<String, _>("quantity"), "1");
    assert_eq!(split[0].get::<String, _>("unit_price"), "60");
    assert_eq!(
        split[0].get::<Option<Uuid>, _>("agency_service_id"),
        Some(agency_service_id)
    );
    assert_eq!(
        split[0].get::<String, _>("description"),
        "Organisation der Behandlung (Folgetermine)"
    );
    assert_eq!(
        split[0].get::<Option<Uuid>, _>("provider_id"),
        Some(provider_id)
    );
    let split_id = split[0].get::<Uuid, _>("id");
    support::wait_until("split planned medical line audit", || async {
        sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM audit_log
                   WHERE action = 'consume_planned_medical_order_leistung'
                     AND entity_id = $1
                     AND context->>'order_leistung_id' = $2
                     AND context->>'split_from_order_leistung_id' = $3
                     AND context->>'remaining_planned_quantity' = '2')"#,
        )
        .bind(order_id)
        .bind(split_id.to_string())
        .bind(planned_block.to_string())
        .fetch_one(&pool)
        .await
        .unwrap()
    })
    .await;

    complete(appointment_ids[2]).await;
    let (block_status, block_quantity, _) = order_service_state(&pool, planned_block).await;
    assert_eq!(
        (block_status.as_str(), block_quantity.as_str()),
        ("planned", "1")
    );
    complete(appointment_ids[3]).await;
    let (block_status, block_quantity, _) = order_service_state(&pool, planned_block).await;
    assert_eq!(
        (block_status.as_str(), block_quantity.as_str()),
        ("delivered", "1")
    );
    let block_appointment: Option<Uuid> = sqlx::query_scalar(
        "SELECT source_medical_appointment_id FROM order_leistungen WHERE id = $1",
    )
    .bind(planned_block)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(block_appointment, Some(appointment_ids[3]));

    // Three units planned, three delivered: nothing counted twice.
    let delivered_units: rust_decimal::Decimal = sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(quantity), 0) FROM order_leistungen
           WHERE order_id = $1 AND agency_service_id = $2 AND status = 'delivered'"#,
    )
    .bind(order_id)
    .bind(agency_service_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(delivered_units, rust_decimal::Decimal::new(4, 0));
    let line_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM order_leistungen WHERE order_id = $1")
            .bind(order_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(line_count, 5);
}

/// QA T2-07 (owner 2026-12-09): one completed visit is one full unit of the
/// treatment organisation. A planned remainder of 0,75 (after 0,25 delivered
/// by hand) is topped up to one unit, and 0,25 delivered by hand never covers
/// a later visit.
#[tokio::test]
async fn a_visit_bills_one_full_treatment_organization_unit() {
    let Some((app, pool, admin_id, _bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("medical-billing-full-unit");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let order_id = seed_order(
        &pool,
        patient_id,
        pm_id,
        &format!("ORD-MEDF-{tag}"),
        "execution",
        "active",
        "Treatment coordination",
    )
    .await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let agency_service_id = seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "treatment_organization",
        "Organisation der Behandlung",
        "2026-01-01",
    )
    .await;
    // 0,25 of the planned unit was delivered by hand; 0,75 stays planned.
    let manual = seed_planned_order_service(
        &pool,
        order_id,
        patient_id,
        Some(agency_service_id),
        "Organisation der Behandlung",
        "0.25",
        3,
    )
    .await;
    sqlx::query(
        "UPDATE order_leistungen SET status = 'delivered', delivered_at = now() WHERE id = $1",
    )
    .bind(manual)
    .execute(&pool)
    .await
    .unwrap();
    let remainder = seed_planned_order_service(
        &pool,
        order_id,
        patient_id,
        Some(agency_service_id),
        "Organisation der Behandlung",
        "0.75",
        2,
    )
    .await;

    let mut appointment_ids = Vec::new();
    for (suffix, date) in [("first", "2026-04-23"), ("second", "2026-04-24")] {
        let appointment_id = seed_appointment(
            &pool,
            patient_id,
            provider_id,
            doctor_id,
            pm_id,
            &format!("Medical full unit {suffix} {tag}"),
            "confirmed",
            date,
        )
        .await;
        sqlx::query("UPDATE appointments SET order_id = $2 WHERE id = $1")
            .bind(appointment_id)
            .bind(order_id)
            .execute(&pool)
            .await
            .unwrap();
        appointment_ids.push(appointment_id);
    }
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    for appointment_id in &appointment_ids {
        let (status, _) = json_request(
            &app,
            "POST",
            &format!("/api/v1/appointments/{appointment_id}/status"),
            &pm_bearer,
            Some(json!({ "status": "completed" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    // The first visit takes the 0,75 remainder, topped up to one unit.
    let first = sqlx::query(
        r#"SELECT status, quantity::text AS quantity, source_medical_appointment_id, notes
           FROM order_leistungen WHERE id = $1"#,
    )
    .bind(remainder)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(first.get::<String, _>("status"), "delivered");
    assert_eq!(
        first
            .get::<String, _>("quantity")
            .parse::<rust_decimal::Decimal>()
            .unwrap(),
        rust_decimal::Decimal::ONE
    );
    assert_eq!(
        first.get::<Option<Uuid>, _>("source_medical_appointment_id"),
        Some(appointment_ids[0])
    );
    let notes = first.get::<Option<String>, _>("notes").unwrap_or_default();
    assert!(
        notes.contains("Menge auf 1 ergänzt (geplant waren 0,75)"),
        "{notes}"
    );

    // The second visit is not covered by the 0,25 delivered by hand: it gets a
    // line of one unit of its own.
    let second: Vec<String> = sqlx::query_scalar(
        r#"SELECT quantity::text FROM order_leistungen
           WHERE order_id = $1 AND source_medical_appointment_id = $2"#,
    )
    .bind(order_id)
    .bind(appointment_ids[1])
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(second.len(), 1, "{second:?}");
    assert_eq!(
        second[0].parse::<rust_decimal::Decimal>().unwrap(),
        rust_decimal::Decimal::ONE
    );
    let delivered_units: rust_decimal::Decimal = sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(quantity), 0) FROM order_leistungen
           WHERE order_id = $1 AND agency_service_id = $2 AND status = 'delivered'"#,
    )
    .bind(order_id)
    .bind(agency_service_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(delivered_units, rust_decimal::Decimal::new(225, 2));
}

#[tokio::test]
async fn interpreter_report_billing_scheduler_backfills_after_catalog_setup_without_duplicates() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interp-billing-scheduler");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let order_id = seed_order(
        &pool,
        patient_id,
        pm_id,
        &format!("ORD-SYNC-{tag}"),
        "intake",
        "active",
        "Interpreter follow-up",
    )
    .await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    deactivate_agency_service_catalog_item(&pool, "interpreter_hours").await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Interpreter scheduler {tag}"),
        "confirmed",
        "2026-04-22",
    )
    .await;

    sqlx::query(
        "UPDATE appointments
         SET order_id = $2, interpreter_id = $3, interpreter_response = 'accepted'
         WHERE id = $1",
    )
    .bind(appointment_id)
    .bind(order_id)
    .bind(interpreter_id)
    .execute(&pool)
    .await
    .unwrap();

    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &interpreter_bearer,
        Some(json!({
            "hours": 3.0,
            "report_text": format!("Missing catalog backfill {tag}"),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report/approve"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "report body: {body:?}");
    assert_eq!(body["approval_status"], "approved");
    assert_eq!(body["billing_sync_status"], "missing_catalog");
    assert!(body["billing_leistung_id"].is_null());

    let state = AppState::new(
        pool.clone(),
        TEST_SECRET,
        SettingsCache::new(TokenSettings::default()),
    );

    let first_run =
        gmed_server::routes::appointments::run_interpreter_report_billing_sync_once(&state)
            .await
            .unwrap();
    assert_eq!(first_run.leistungen_created, 0);
    assert_eq!(first_run.missing_catalog, 1);

    seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "interpreter_hours",
        "Interpreter hours",
        "2026-01-01",
    )
    .await;

    let second_run =
        gmed_server::routes::appointments::run_interpreter_report_billing_sync_once(&state)
            .await
            .unwrap();
    assert_eq!(second_run.leistungen_created, 1);
    assert_eq!(second_run.missing_catalog, 0);

    let third_run =
        gmed_server::routes::appointments::run_interpreter_report_billing_sync_once(&state)
            .await
            .unwrap();
    assert_eq!(third_run.leistungen_created, 0);
    assert_eq!(third_run.missing_catalog, 0);
    assert_eq!(third_run.missing_order, 0);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["billing_sync_status"], "synced");
    assert_eq!(body["billing_service_key"], "interpreter_hours");
}

#[tokio::test]
async fn approved_interpreter_report_without_order_exposes_missing_order_billing_projection() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interp-billing-missing-order");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Interpreter no-order {tag}"),
        "confirmed",
        "2026-04-23",
    )
    .await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": interpreter_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &interpreter_bearer,
        Some(json!({
            "hours": 1.5,
            "report_text": format!("No order yet {tag}"),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let report_id = body["id"].as_str().unwrap().to_string();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report/approve"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["approval_status"], "approved");
    assert_eq!(body["billing_sync_status"], "missing_order");
    assert!(body["billing_leistung_id"].is_null());
    assert!(body["billing_service_key"].is_null());

    let synced_count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM order_leistungen WHERE source_interpreter_report_id::text = $1",
    )
    .bind(report_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(synced_count, 0);
}

#[tokio::test]
async fn patient_portal_account_activation_requires_membership_and_links_account() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("portal-account");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let email = format!("{tag}@portal.example");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/portal-account/activate"),
        &bearer,
        Some(json!({
            "email": email,
            "password": "Portal!1234",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["message"],
        "Assign a service package before activating the patient account"
    );

    let package_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO service_packages (package_key, name, created_by)
           VALUES ($1, $2, $3)
           RETURNING id"#,
    )
    .bind(format!("PKG-{tag}"))
    .bind(format!("Membership {tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO patient_service_packages (
               patient_id, package_id, status, assigned_by
           ) VALUES ($1, $2, 'active', $3)"#,
    )
    .bind(patient_id)
    .bind(package_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/portal-account/activate"),
        &bearer,
        Some(json!({
            "email": email,
            "password": "Portal!1234",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["email"], email);
    assert_eq!(body["role"], "patient");
    assert_eq!(body["is_active"], true);
    assert_eq!(body["created"], true);

    let portal_user_id = Uuid::parse_str(body["user_id"].as_str().unwrap()).unwrap();
    let user = sqlx::query("SELECT email, password_hash, role, is_active FROM users WHERE id = $1")
        .bind(portal_user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(user.get::<String, _>("email"), email);
    assert_eq!(user.get::<String, _>("role"), "patient");
    assert!(user.get::<bool, _>("is_active"));
    assert!(
        password::verify_password("Portal!1234", &user.get::<String, _>("password_hash")).unwrap()
    );

    let active_link_count = sqlx::query_scalar::<_, i64>(
        r#"SELECT count(*)
           FROM patient_assignments
           WHERE patient_id = $1
             AND user_id = $2
             AND revoked_at IS NULL"#,
    )
    .bind(patient_id)
    .bind(portal_user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active_link_count, 1);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/portal-account/activate"),
        &bearer,
        Some(json!({
            "email": email,
            "password": "Changed!5678",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user_id"], portal_user_id.to_string());
    assert_eq!(body["created"], false);

    let refreshed_hash =
        sqlx::query_scalar::<_, String>("SELECT password_hash FROM users WHERE id = $1")
            .bind(portal_user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(password::verify_password("Changed!5678", &refreshed_hash).unwrap());
}

#[tokio::test]
async fn patient_assignment_chain_enforces_supported_roles() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("assign-chain");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let teamlead_id = seed_user(&pool, &tag, "teamlead_interpreter").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, teamlead_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let teamlead_bearer = auth_header_for(teamlead_id, "teamlead_interpreter");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/assign"),
        &pm_bearer,
        Some(json!({ "user_id": interpreter_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/assign"),
        &pm_bearer,
        Some(json!({ "user_id": concierge_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/assign"),
        &pm_bearer,
        Some(json!({ "user_id": billing_id })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["message"],
        "This role cannot assign the selected user role"
    );

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/assign"),
        &teamlead_bearer,
        Some(json!({ "user_id": interpreter_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/assign"),
        &teamlead_bearer,
        Some(json!({ "user_id": concierge_id })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/assignments"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["user_id"] == interpreter_id.to_string())
    );
    assert!(
        items
            .iter()
            .any(|item| item["user_id"] == concierge_id.to_string())
    );
}

#[tokio::test]
async fn patient_assignment_creates_assign_and_revoke_notifications_without_duplicates() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("assign-notifications");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    let concierge_id = seed_user(&pool, &format!("{tag}-concierge"), "concierge").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/assign"),
        &pm_bearer,
        Some(json!({ "user_id": concierge_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let assignment_rows = sqlx::query(
        r#"SELECT title, body
           FROM user_notifications
           WHERE user_id = $1
             AND kind = 'patient_assignment'
             AND entity_type = 'patient'
             AND entity_id = $2
           ORDER BY created_at ASC"#,
    )
    .bind(concierge_id)
    .bind(patient_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(assignment_rows.len(), 1);
    let assignment_title = assignment_rows[0].get::<String, _>("title");
    let assignment_body = assignment_rows[0].get::<String, _>("body");
    assert!(assignment_title.contains("New patient assignment"));
    assert!(assignment_body.contains(&format!("PT-{tag}")));

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/assign"),
        &pm_bearer,
        Some(json!({ "user_id": concierge_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let assignment_count: i64 = sqlx::query_scalar(
        r#"SELECT count(*)
           FROM user_notifications
           WHERE user_id = $1
             AND kind = 'patient_assignment'
             AND entity_type = 'patient'
             AND entity_id = $2"#,
    )
    .bind(concierge_id)
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(assignment_count, 1);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/revoke"),
        &pm_bearer,
        Some(json!({ "user_id": concierge_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let revoke_rows = sqlx::query(
        r#"SELECT title, body
           FROM user_notifications
           WHERE user_id = $1
             AND kind = 'patient_assignment_revoked'
             AND entity_type = 'patient'
             AND entity_id = $2
           ORDER BY created_at ASC"#,
    )
    .bind(concierge_id)
    .bind(patient_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(revoke_rows.len(), 1);
    let revoke_title = revoke_rows[0].get::<String, _>("title");
    let revoke_body = revoke_rows[0].get::<String, _>("body");
    assert!(revoke_title.contains("Patient assignment revoked"));
    assert!(revoke_body.contains(&format!("PT-{tag}")));
}

#[tokio::test]
async fn patient_vitals_round_trip_and_clinical_warnings_flow_through_profile() {
    let Some((app, pool, admin_id, ceo_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-vitals");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &pm_bearer,
        Some(json!({
            "clinical_warnings": "Latex allergy\nMonitor blood pressure before sedation",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/vitals"),
        &ceo_bearer,
        Some(json!({
            "measured_at": "2026-04-14T09:45:00Z",
            "bp_systolic": 125.0,
            "bp_diastolic": 82.0,
            "heart_rate": 71,
            "weight_kg": 72.0,
            "height_cm": 175.0,
            "notes": "Pre-op baseline",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/vitals"),
        &ceo_bearer,
        Some(json!({
            "measured_at": "2026-04-13T08:15:00Z",
            "weight_kg": 71.2,
            "heart_rate": 69,
            "notes": "Day-before intake",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        detail["clinical_warnings"],
        "Latex allergy\nMonitor blood pressure before sedation"
    );

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/vitals"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 2);
    let items = body["items"].as_array().expect("vitals array");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["measured_at"], "2026-04-14T09:45:00+00:00");
    assert_eq!(items[0]["bp_systolic"], 125.0);
    assert_eq!(items[0]["bp_diastolic"], 82.0);
    assert_eq!(items[0]["heart_rate"], 71);
    assert_eq!(items[0]["weight_kg"], 72.0);
    assert_eq!(items[0]["height_cm"], 175.0);
    let bmi = items[0]["bmi"].as_f64().expect("bmi");
    assert!(
        (bmi - 23.5).abs() < 0.05,
        "expected auto-computed bmi close to 23.5, got {bmi}"
    );
    assert_eq!(items[0]["notes"], "Pre-op baseline");
    assert_eq!(items[1]["measured_at"], "2026-04-13T08:15:00+00:00");
}

#[tokio::test]
async fn billing_cannot_access_patient_vitals_routes() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-vitals-deny");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &format!("{tag}-billing"), "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/vitals"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/vitals"),
        &billing_bearer,
        Some(json!({
            "measured_at": "2026-04-14T09:45:00Z",
            "heart_rate": 70,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn patient_card_entries_round_trip_and_appear_in_timeline() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-card-entry");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/card-entries"),
        &pm_bearer,
        Some(json!({
            "entry_date": "2026-04-14T11:30:00Z",
            "category": "medical_update",
            "source": "Clinic intake call",
            "content": "Patient reports increased dizziness after morning medication adjustment.",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/card-entries"),
        &pm_bearer,
        Some(json!({
            "entry_date": "2026-04-13T16:10:00Z",
            "category": "followup_note",
            "source": "Patient",
            "content": "Symptoms improved by the evening after hydration.",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/card-entries"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 2);
    let items = body["items"].as_array().expect("card entries array");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["category"], "medical_update");
    assert_eq!(items[0]["source"], "Clinic intake call");
    assert_eq!(
        items[0]["content"],
        "Patient reports increased dizziness after morning medication adjustment."
    );
    assert_eq!(items[1]["category"], "followup_note");

    let (status, timeline) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline?entity_type=card_entry"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let timeline_items = timeline["items"].as_array().expect("timeline items");
    assert_eq!(timeline_items.len(), 2);
    assert_eq!(timeline_items[0]["entity_type"], "card_entry");
    assert_eq!(timeline_items[0]["category"], "medical_update");
    assert_eq!(timeline_items[0]["status"], "logged");
    let source_label = timeline_items[0]["source_label"]
        .as_str()
        .expect("source label");
    assert!(source_label.contains("Clinic intake call"));
    assert!(source_label.contains(&format!("patient_manager {tag}-pm")));
}

#[tokio::test]
async fn billing_cannot_access_patient_card_entries_routes() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-card-entry-deny");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &format!("{tag}-billing"), "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/card-entries"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/card-entries"),
        &billing_bearer,
        Some(json!({
            "entry_date": "2026-04-14T11:30:00Z",
            "category": "warning",
            "content": "Finance role should not create clinical entries.",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn patient_medical_orders_round_trip_status_update_and_timeline() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-medical-order");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, create_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/medical-orders"),
        &pm_bearer,
        Some(json!({
            "order_date": "2026-04-14T12:00:00Z",
            "order_type": "physiotherapy",
            "title": "Physiotherapy 2x weekly",
            "instructions": "Start with lumbar stabilization and gait assessment for six weeks.",
            "due_date": "2026-05-26",
            "source": "Discharge note",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let medical_order_id = create_body["id"].as_str().expect("medical order id");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/medical-orders"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);
    let items = body["items"].as_array().expect("medical orders array");
    assert_eq!(items[0]["order_type"], "physiotherapy");
    assert_eq!(items[0]["status"], "active");
    assert_eq!(items[0]["due_date"], "2026-05-26");
    assert_eq!(items[0]["source"], "Discharge note");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/medical-orders/{medical_order_id}/update"),
        &pm_bearer,
        Some(json!({
            "status": "completed",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/medical-orders"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().expect("medical orders array");
    assert_eq!(items[0]["status"], "completed");

    let (status, timeline) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline?entity_type=medical_order"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let timeline_items = timeline["items"].as_array().expect("timeline items");
    assert_eq!(timeline_items.len(), 1);
    assert_eq!(timeline_items[0]["entity_type"], "medical_order");
    assert_eq!(timeline_items[0]["category"], "physiotherapy");
    assert_eq!(timeline_items[0]["status"], "completed");
    assert_eq!(timeline_items[0]["title"], "Physiotherapy 2x weekly");
}

#[tokio::test]
async fn billing_cannot_access_patient_medical_orders_routes() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-medical-order-deny");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &format!("{tag}-billing"), "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/medical-orders"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/medical-orders"),
        &billing_bearer,
        Some(json!({
            "order_date": "2026-04-14T12:00:00Z",
            "order_type": "other",
            "title": "Forbidden finance mutation",
            "instructions": "Should not be allowed.",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn patient_risk_scores_round_trip_and_timeline() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-risk-score");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/risk-scores"),
        &pm_bearer,
        Some(json!({
            "computed_at": "2026-04-14T14:15:00Z",
            "score_type": "cha2ds2_vasc",
            "score_value": 4.0,
            "scale_max": 9.0,
            "interpretation": "Moderate-to-high stroke risk. Anticoagulation review required.",
            "source": "Cardiology review",
            "inputs": {
                "age_65_74": true,
                "hypertension": true,
                "diabetes": false,
                "prior_stroke_tia": true
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/risk-scores"),
        &pm_bearer,
        Some(json!({
            "computed_at": "2026-04-13T09:00:00Z",
            "score_type": "fall_risk",
            "score_value": 2.0,
            "scale_max": 5.0,
            "interpretation": "Needs escort support during transfers.",
            "source": "Nursing intake"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/risk-scores"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 2);
    let items = body["items"].as_array().expect("risk scores array");
    assert_eq!(items[0]["score_type"], "cha2ds2_vasc");
    assert_eq!(items[0]["score_value"], 4.0);
    assert_eq!(items[0]["scale_max"], 9.0);
    assert_eq!(items[0]["source"], "Cardiology review");
    assert_eq!(items[0]["inputs"]["hypertension"], true);
    assert_eq!(items[1]["score_type"], "fall_risk");

    let (status, timeline) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline?entity_type=risk_score"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let timeline_items = timeline["items"].as_array().expect("timeline items");
    assert_eq!(timeline_items.len(), 2);
    assert_eq!(timeline_items[0]["entity_type"], "risk_score");
    assert_eq!(timeline_items[0]["category"], "cha2ds2_vasc");
    assert_eq!(timeline_items[0]["status"], "recorded");
    let source_label = timeline_items[0]["source_label"]
        .as_str()
        .expect("source label");
    assert!(source_label.contains("Cardiology review"));
    assert!(source_label.contains(&format!("patient_manager {tag}-pm")));
}

#[tokio::test]
async fn billing_cannot_access_patient_risk_scores_routes() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-risk-score-deny");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &format!("{tag}-billing"), "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/risk-scores"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/risk-scores"),
        &billing_bearer,
        Some(json!({
            "computed_at": "2026-04-14T14:15:00Z",
            "score_type": "other",
            "score_value": 1.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn interpreter_and_concierge_only_see_assigned_patients() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-visibility");
    let visible_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-visible")).await;
    let hidden_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-hidden")).await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;

    seed_patient_assignment(&pool, visible_patient_id, interpreter_id, admin_id).await;
    seed_patient_assignment(&pool, visible_patient_id, concierge_id, admin_id).await;

    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let concierge_bearer = auth_header_for(concierge_id, "concierge");

    let (status, body) =
        json_request(&app, "GET", "/api/v1/patients", &interpreter_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["id"] == visible_patient_id.to_string())
    );
    assert!(
        !items
            .iter()
            .any(|item| item["id"] == hidden_patient_id.to_string())
    );

    let (status, body) =
        json_request(&app, "GET", "/api/v1/patients", &concierge_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["id"] == visible_patient_id.to_string())
    );
    assert!(
        !items
            .iter()
            .any(|item| item["id"] == hidden_patient_id.to_string())
    );
}

#[tokio::test]
async fn teamlead_only_sees_assigned_patients_and_appointments() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("teamlead-visibility");
    let visible_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-visible")).await;
    let hidden_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-hidden")).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let visible_appointment_id = seed_appointment(
        &pool,
        visible_patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Assigned interpreter slot",
        "planned",
        "2026-04-20",
    )
    .await;
    let hidden_appointment_id = seed_appointment(
        &pool,
        hidden_patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Hidden interpreter slot",
        "planned",
        "2026-04-21",
    )
    .await;
    let teamlead_id = seed_user(&pool, &tag, "teamlead_interpreter").await;
    seed_patient_assignment(&pool, visible_patient_id, teamlead_id, admin_id).await;

    let teamlead_bearer = auth_header_for(teamlead_id, "teamlead_interpreter");

    let (status, body) =
        json_request(&app, "GET", "/api/v1/patients", &teamlead_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["id"] == visible_patient_id.to_string())
    );
    assert!(
        !items
            .iter()
            .any(|item| item["id"] == hidden_patient_id.to_string())
    );

    let (status, body) =
        json_request(&app, "GET", "/api/v1/appointments", &teamlead_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["id"] == visible_appointment_id.to_string())
    );
    assert!(
        !items
            .iter()
            .any(|item| item["id"] == hidden_appointment_id.to_string())
    );
}

#[tokio::test]
async fn appointment_payload_reports_whether_the_caller_can_change_it() {
    let Some((app, pool, admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-can-edit");
    let team_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-team")).await;
    let own_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-own")).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let teamlead_id = seed_user(&pool, &format!("{tag}-tl"), "teamlead_interpreter").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;
    let concierge_id = seed_user(&pool, &format!("{tag}-conc"), "concierge").await;
    seed_patient_assignment(&pool, own_patient_id, teamlead_id, admin_id).await;
    seed_patient_assignment(&pool, team_patient_id, concierge_id, admin_id).await;

    // A visit of the team (a booked interpreter) for a patient the team lead
    // is not assigned to, and a visit of the team lead's own patient.
    let team_visit = seed_appointment(
        &pool,
        team_patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Team visit",
        "confirmed",
        "2026-10-05",
    )
    .await;
    sqlx::query(
        "UPDATE appointments SET interpreter_id = $2, interpreter_response = 'accepted' WHERE id = $1",
    )
    .bind(team_visit)
    .bind(interpreter_id)
    .execute(&pool)
    .await
    .unwrap();
    let own_visit = seed_appointment(
        &pool,
        own_patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Own patient visit",
        "planned",
        "2026-10-06",
    )
    .await;

    let detail_can_edit = |bearer: String, appointment_id: Uuid| {
        let app = app.clone();
        async move {
            let (status, body) = json_request(
                &app,
                "GET",
                &format!("/api/v1/appointments/{appointment_id}"),
                &bearer,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body["can_edit"].as_bool().expect("can_edit flag")
        }
    };
    let listed_can_edit = |bearer: String| {
        let app = app.clone();
        async move {
            let (status, body) = json_request(
                &app,
                "GET",
                "/api/v1/appointments?date_from=2026-10-05&date_to=2026-10-06",
                &bearer,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body.as_array()
                .unwrap()
                .iter()
                .filter(|item| {
                    item["id"] == team_visit.to_string() || item["id"] == own_visit.to_string()
                })
                .map(|item| {
                    (
                        item["id"].as_str().unwrap().to_string(),
                        item["can_edit"].as_bool().expect("can_edit flag"),
                    )
                })
                .collect::<std::collections::HashMap<_, _>>()
        }
    };

    // The team lead opens the team visit to review its report but cannot
    // change it; the server refuses the edit the flag withholds.
    let teamlead_bearer = auth_header_for(teamlead_id, "teamlead_interpreter");
    assert!(!detail_can_edit(teamlead_bearer.clone(), team_visit).await);
    assert!(detail_can_edit(teamlead_bearer.clone(), own_visit).await);
    let listed = listed_can_edit(teamlead_bearer.clone()).await;
    assert_eq!(listed.get(&team_visit.to_string()), Some(&false));
    assert_eq!(listed.get(&own_visit.to_string()), Some(&true));
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{team_visit}/update"),
        &teamlead_bearer,
        Some(json!({ "title": "Team visit moved", "date": "2026-10-07" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // The CEO changes every appointment; the booked interpreter has no
    // appointments.edit; the concierge sees the medical visit as a blocked slot.
    assert!(detail_can_edit(admin_bearer.clone(), team_visit).await);
    assert!(!detail_can_edit(auth_header_for(interpreter_id, "interpreter"), team_visit).await);
    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    assert!(!detail_can_edit(concierge_bearer.clone(), team_visit).await);
    let listed = listed_can_edit(concierge_bearer).await;
    assert_eq!(listed.get(&team_visit.to_string()), Some(&false));
}

#[tokio::test]
async fn patient_detail_view_audit_logs_visible_fields_for_role_filtered_payload() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-view-audit");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query("UPDATE patients SET functional_labels = $2, email = $3 WHERE id = $1")
        .bind(patient_id)
        .bind(vec!["vip".to_string(), "high_risk".to_string()])
        .bind("masked-interpreter@example.com")
        .execute(&pool)
        .await
        .unwrap();
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.get("email").is_some());
    assert!(body.get("insurance_provider").is_none());
    assert!(body.get("insurance_number").is_none());
    assert!(body.get("legal_status").is_none());
    assert!(body.get("notes").is_none());
    assert_eq!(body["functional_labels"][0], "vip");
    assert_eq!(body["functional_labels"][1], "high_risk");
    // The card is told which groups are hidden for the role, so it shows
    // "hidden" instead of "not set" or an unstarted legal status (QA B-14).
    let hidden = body["hidden_fields"].as_array().expect("hidden_fields");
    for group in ["insurance", "address", "passport", "legal_status", "notes"] {
        assert!(
            hidden.iter().any(|field| field == group),
            "{group}: {hidden:?}"
        );
    }
    for group in ["email", "phone", "name"] {
        assert!(
            hidden.iter().all(|field| field != group),
            "{group}: {hidden:?}"
        );
    }

    support::wait_until("interpreter patient view audit context", || async {
        let exists: Option<Value> = sqlx::query_scalar(
            r#"SELECT context
               FROM audit_log
               WHERE action = 'view_patient'
                 AND entity_type = 'patient'
                 AND entity_id = $1
               ORDER BY created_at DESC
               LIMIT 1"#,
        )
        .bind(patient_id)
        .fetch_optional(&pool)
        .await
        .unwrap();
        exists.is_some()
    })
    .await;
    let context: Value = sqlx::query_scalar(
        r#"SELECT context
           FROM audit_log
           WHERE action = 'view_patient'
             AND entity_type = 'patient'
             AND entity_id = $1
           ORDER BY created_at DESC
           LIMIT 1"#,
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(context["role"], "interpreter");
    let visible_fields = context["visible_fields"]
        .as_array()
        .expect("visible_fields array");
    assert!(visible_fields.iter().any(|field| field == "email"));
    assert!(
        visible_fields
            .iter()
            .all(|field| field != "insurance_provider")
    );
    assert!(
        visible_fields
            .iter()
            .all(|field| field != "insurance_number")
    );
    assert!(visible_fields.iter().all(|field| field != "legal_status"));
    assert!(visible_fields.iter().all(|field| field != "notes"));
    assert!(
        visible_fields
            .iter()
            .any(|field| field == "functional_labels")
    );
}

#[tokio::test]
async fn ceo_assistant_reads_the_catalogues_and_tabs_its_pages_use() {
    // QA E-41 (2026-10-11): the read-only assistant opened pages whose filters
    // and tabs stayed empty because the catalogue/meta reads answered 403.
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("ceo-assistant-reads");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let assistant = auth_header_for(
        seed_user(&pool, &tag, "ceo_assistant").await,
        "ceo_assistant",
    );
    for path in [
        "/api/v1/providers/taxonomy".to_string(),
        "/api/v1/providers/specializations".to_string(),
        "/api/v1/providers/insurance-providers".to_string(),
        "/api/v1/providers/staff-roles".to_string(),
        "/api/v1/appointments/meta/interpreters".to_string(),
        "/api/v1/appointments/meta/staff".to_string(),
        format!("/api/v1/patients/{patient_id}/relations"),
        format!("/api/v1/patients/{patient_id}/recommendations"),
    ] {
        let (status, body) = json_request(&app, "GET", &path, &assistant, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }
    // Interpreters read the provider catalogues of the provider page too.
    for role in ["interpreter", "teamlead_interpreter"] {
        let bearer = auth_header_for(seed_user(&pool, &format!("{tag}-{role}"), role).await, role);
        for path in [
            "/api/v1/providers/specializations",
            "/api/v1/providers/insurance-providers",
            "/api/v1/providers/staff-roles",
        ] {
            let (status, body) = json_request(&app, "GET", path, &bearer, None).await;
            assert_eq!(status, StatusCode::OK, "{role} {path}: {body}");
        }
    }
    // Recommendations are clinical: the technical admin gets none of them.
    let it_admin = auth_header_for(seed_user(&pool, &tag, "it_admin").await, "it_admin");
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/recommendations"),
        &it_admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// Owner decision 2026-10-11: the CEO Assistant reads the whole patient card
/// (insurance, labels, address, passport, emergency contact, legal status,
/// notes) and changes nothing.
#[tokio::test]
async fn ceo_assistant_reads_the_whole_patient_card_and_changes_nothing() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("ceo-assistant-patient-registry");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"UPDATE patients
           SET phone_primary = $2,
               email = $3,
               nationality = $4,
               residence_country = $5,
               languages = $6,
               functional_labels = $7,
               insurance_provider = $8,
               insurance_number = $9,
               insurance_type = $10,
               legal_status = $11,
               notes = $12,
               address_street = 'Musterstr. 1',
               address_city = 'Berlin',
               emergency_contact_name = 'Ben Muster',
               passport_number = 'C01X00T47'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind("+49 123 4567")
    .bind("assistant-visible@example.com")
    .bind("DE")
    .bind("Germany")
    .bind(vec!["de".to_string(), "en".to_string()])
    .bind(vec!["vip".to_string(), "high_risk".to_string()])
    .bind("AOK")
    .bind("POL-123")
    .bind("private")
    .bind(json!({ "restriction_hold": true }))
    .bind("Internal note for the assistant")
    .execute(&pool)
    .await
    .unwrap();

    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");

    let (status, body) =
        json_request(&app, "GET", "/api/v1/patients", &assistant_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    let summary = items
        .iter()
        .find(|item| item["id"] == patient_id.to_string())
        .cloned()
        .expect("patient visible in ceo assistant registry");
    assert_eq!(summary["first_name"], format!("First {tag}"));
    assert_eq!(summary["email"], "assistant-visible@example.com");
    assert_eq!(summary["phone_primary"], "+49 123 4567");
    assert_eq!(summary["insurance_provider"], "AOK");
    assert_eq!(summary["insurance_type"], "private");
    assert_eq!(summary["functional_labels"], json!(["vip", "high_risk"]));

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["first_name"], format!("First {tag}"));
    assert_eq!(detail["last_name"], format!("Last {tag}"));
    assert_eq!(detail["email"], "assistant-visible@example.com");
    assert_eq!(detail["phone_primary"], "+49 123 4567");
    assert_eq!(detail["nationality"], "DE");
    assert_eq!(detail["residence_country"], "Germany");
    assert_eq!(detail["languages"][0], "de");
    assert_eq!(detail["languages"][1], "en");
    assert_eq!(detail["insurance_provider"], "AOK");
    assert_eq!(detail["insurance_number"], "POL-123");
    assert_eq!(detail["insurance_type"], "private");
    assert_eq!(detail["functional_labels"], json!(["vip", "high_risk"]));
    assert_eq!(detail["legal_status"]["restriction_hold"], true);
    assert_eq!(detail["notes"], "Internal note for the assistant");
    assert_eq!(detail["address_street"], "Musterstr. 1");
    assert_eq!(detail["emergency_contact_name"], "Ben Muster");
    assert_eq!(detail["passport_number"], "C01X00T47");
    // Nothing of the card is hidden from the assistant any more (QA E-29 named
    // the hidden groups before the owner opened the whole card).
    let hidden = detail["hidden_fields"].as_array().expect("hidden_fields");
    assert!(hidden.is_empty(), "{hidden:?}");

    // Read-only: the server refuses every change of the card.
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &assistant_bearer,
        Some(json!({ "notes": "changed by the assistant" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let notes: Option<String> = sqlx::query_scalar("SELECT notes FROM patients WHERE id = $1")
        .bind(patient_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(notes.as_deref(), Some("Internal note for the assistant"));

    support::wait_until("ceo assistant patient view audit context", || async {
        let exists: Option<Value> = sqlx::query_scalar(
            r#"SELECT context
               FROM audit_log
               WHERE action = 'view_patient'
                 AND entity_type = 'patient'
                 AND entity_id = $1
               ORDER BY created_at DESC
               LIMIT 1"#,
        )
        .bind(patient_id)
        .fetch_optional(&pool)
        .await
        .unwrap();
        exists.is_some()
    })
    .await;
    let context: Value = sqlx::query_scalar(
        r#"SELECT context
           FROM audit_log
           WHERE action = 'view_patient'
             AND entity_type = 'patient'
             AND entity_id = $1
           ORDER BY created_at DESC
           LIMIT 1"#,
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(context["role"], "ceo_assistant");
    let visible_fields = context["visible_fields"]
        .as_array()
        .expect("visible_fields array");
    assert!(visible_fields.iter().any(|field| field == "email"));
    assert!(visible_fields.iter().any(|field| field == "phone_primary"));
    for field in [
        "insurance_provider",
        "insurance_number",
        "functional_labels",
        "legal_status",
        "notes",
        "address_street",
        "passport_number",
    ] {
        assert!(
            visible_fields.iter().any(|visible| visible == field),
            "{field}: {visible_fields:?}"
        );
    }
}

#[tokio::test]
async fn sales_cannot_open_patient_registry() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("sales-patient-registry-block");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let sales_id = seed_user(&pool, &tag, "sales").await;
    let sales_bearer = auth_header_for(sales_id, "sales");

    let (status, _) = json_request(&app, "GET", "/api/v1/patients", &sales_bearer, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}"),
        &sales_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn ceo_can_open_patient_registry_case_and_reports_workspace() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("ceo-rbac-full");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let case_id = seed_case(
        &pool,
        patient_id,
        admin_id,
        &format!("C-{tag}"),
        "open",
        "Restricted clinical context",
    )
    .await;
    let ceo_bearer = auth_header_for(admin_id, "ceo");

    let (status, body) = json_request(&app, "GET", "/api/v1/patients", &ceo_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.as_array().is_some_and(|patients| patients
            .iter()
            .any(|patient| patient["id"] == json!(patient_id.to_string()))),
        "CEO should see the seeded patient in the registry: {body}"
    );

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], json!(patient_id.to_string()));

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], json!(case_id.to_string()));

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/stats/reports/workspace",
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body["allowed_sections"]
            .as_array()
            .is_some_and(|sections| sections
                .iter()
                .any(|section| section.as_str() == Some("provider_costs"))),
        "CEO should receive full reports workspace sections: {body}"
    );
}

#[tokio::test]
async fn billing_cannot_open_medical_case_detail() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("billing-case-block");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let case_id = seed_case(
        &pool,
        patient_id,
        admin_id,
        &format!("C-{tag}"),
        "open",
        "Billing must not see medical details",
    )
    .await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn patient_manager_can_fetch_patient_label_payload() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-label");
    let patient_uuid = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    seed_patient_assignment(&pool, patient_uuid, pm_id, admin_id).await;

    sqlx::query(
        r#"UPDATE patients
           SET title = $2,
               first_name = $3,
               last_name = $4,
               birth_date = $5,
               gender = $6,
               nationality = $7,
               residence_country = $8,
               insurance_provider = $9
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .bind("Dr.")
    .bind("Max")
    .bind("Mustermann")
    .bind(parse_date("1990-04-10"))
    .bind("male")
    .bind("Deutschland")
    .bind("Germany")
    .bind("AXA")
    .execute(&pool)
    .await
    .unwrap();

    for (key, value, description) in [
        ("agency_name", "GMED Ops", "Agency name"),
        ("agency_care_of", "c/o GMED Ops", "Agency care of"),
        // A multi-line address is stored as a JSONB string with an escaped
        // line break; the label must return the decoded newline.
        (
            "agency_address",
            "Main Street 1\n10115 Berlin",
            "Agency address",
        ),
        ("agency_phone", "+49 30 000000", "Agency phone"),
        ("agency_email", "ops@gmed.de", "Agency email"),
    ] {
        sqlx::query(
            r#"INSERT INTO system_settings (key, value, description, updated_by)
               VALUES ($1, to_jsonb($2::text), $3, $4)
               ON CONFLICT (key)
               DO UPDATE SET
                   value = EXCLUDED.value,
                   description = EXCLUDED.description,
                   updated_by = EXCLUDED.updated_by,
                   updated_at = now()"#,
        )
        .bind(key)
        .bind(value)
        .bind(description)
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap();
    }

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_uuid}/label?format=sheet-70x37"),
        &pm_bearer,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["patient_id"], format!("PT-{tag}"));
    assert_eq!(body["salutation"], "Herr");
    assert_eq!(body["country_code"], "DE");
    assert_eq!(body["insurance_provider"], "AXA");
    assert_eq!(body["format"]["id"], "sheet-70x37");
    assert_eq!(body["agency"]["care_of"], "c/o GMED Ops");
    assert_eq!(body["agency"]["address"], "Main Street 1\n10115 Berlin");
    assert!(
        !body["agency"]["address"]
            .as_str()
            .unwrap_or_default()
            .contains("\\n"),
        "the label must not show a literal escape: {body}"
    );
    assert_eq!(body["agency"]["phone"], "+49 30 000000");
    assert_eq!(body["agency"]["email"], "ops@gmed.de");
    assert!(
        body["available_formats"]
            .as_array()
            .expect("available formats array")
            .len()
            >= 3
    );

    support::wait_until("patient label generation audit context", || async {
        let exists: Option<Value> = sqlx::query_scalar(
            r#"SELECT context
               FROM audit_log
               WHERE action = 'generate_patient_label'
                 AND entity_type = 'patient'
                 AND entity_id = $1
               ORDER BY created_at DESC
               LIMIT 1"#,
        )
        .bind(patient_uuid)
        .fetch_optional(&pool)
        .await
        .unwrap();
        exists.is_some()
    })
    .await;
    let context: Value = sqlx::query_scalar(
        r#"SELECT context
           FROM audit_log
           WHERE action = 'generate_patient_label'
             AND entity_type = 'patient'
             AND entity_id = $1
           ORDER BY created_at DESC
           LIMIT 1"#,
    )
    .bind(patient_uuid)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(context["format"], "sheet-70x37");
    assert_eq!(context["country_code"], "DE");
}

#[tokio::test]
async fn interpreter_cannot_fetch_patient_label_payload() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-label-forbidden");
    let patient_uuid = seed_patient(&pool, admin_id, &tag).await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    seed_patient_assignment(&pool, patient_uuid, interpreter_id, admin_id).await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_uuid}/label"),
        &interpreter_bearer,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], "Insufficient permissions");
}

#[tokio::test]
async fn patient_label_pdf_prints_the_word_sheet_and_single_labels() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-label-pdf");
    let patient_uuid = seed_patient(&pool, admin_id, &tag).await;
    let number = format!("P-{}", &tag[tag.len() - 8..]);
    sqlx::query(
        r#"UPDATE patients
           SET patient_id = $2, first_name = 'Erika', last_name = 'Beispiel',
               birth_date = '1951-03-02', gender = 'female',
               insurance_type = 'self_pay', insurance_provider = NULL,
               languages = ARRAY['de', 'ru'], citizenships = ARRAY['UA']
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .bind(&number)
    .execute(&pool)
    .await
    .unwrap();
    for (key, value) in [
        ("agency_name", "GMED Label Test"),
        ("agency_care_of", "Kontakt Person"),
        (
            "agency_address",
            "Teststraße 1 · 12345 Musterstadt · Deutschland",
        ),
        ("agency_phone", "+49 30 1234567"),
        ("agency_email", "office@example.test"),
    ] {
        sqlx::query(
            r#"INSERT INTO system_settings (key, value, description, updated_by)
               VALUES ($1, to_jsonb($2::text), $1, $3)
               ON CONFLICT (key)
               DO UPDATE SET value = EXCLUDED.value, updated_at = now()"#,
        )
        .bind(key)
        .bind(value)
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap();
    }

    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    seed_patient_assignment(&pool, patient_uuid, pm_id, admin_id).await;
    let path = |format: &str| format!("/api/v1/patients/{patient_uuid}/label.pdf?format={format}");

    let (status, sheet) = bytes_request(&app, "GET", &path("sheet-70x37"), &pm_bearer).await;
    assert_eq!(status, StatusCode::OK);
    assert!(sheet.starts_with(b"%PDF"));
    let text = pdf_extract::extract_text_from_mem(&sheet).unwrap();
    assert_eq!(text.matches(&format!("ID: {number}")).count(), 12, "{text}");
    assert_eq!(text.matches("Beispiel, Erika").count(), 18, "{text}");
    assert_eq!(text.matches("geb. am 02.03.1951").count(), 18, "{text}");
    assert_eq!(text.matches("KT1: SZ").count(), 6, "{text}");
    assert_eq!(text.matches("UKR").count(), 6, "{text}");
    assert_eq!(text.matches("Frau").count(), 18, "{text}");
    assert_eq!(text.matches("c/o Kontakt Person").count(), 9, "{text}");
    assert_eq!(text.matches("12345 Musterstadt").count(), 9, "{text}");
    assert!(!text.contains("Deutschland"), "{text}");
    assert_eq!(text.matches("Tel.: +49 30 1234567").count(), 6, "{text}");
    assert_eq!(
        text.matches("E-Mail: office@example.test").count(),
        6,
        "{text}"
    );

    for format in ["compact-90x48", "standard-105x74"] {
        let (status, pdf) = bytes_request(&app, "GET", &path(format), &pm_bearer).await;
        assert_eq!(status, StatusCode::OK, "{format}");
        let text = pdf_extract::extract_text_from_mem(&pdf).unwrap();
        assert_eq!(text.matches(&format!("ID: {number}")).count(), 1, "{text}");
        assert!(
            text.contains("Beispiel, Erika") && text.contains("KT2:"),
            "{text}"
        );
        assert!(!text.contains("c/o"), "{text}");
    }

    let (status, _) = bytes_request(&app, "GET", &path("a4-poster"), &pm_bearer).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // The CEO assistant reads the card and may print; roles without the card
    // (Billing, interpreters) and a PM without the patient may not.
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let (status, _) = bytes_request(
        &app,
        "GET",
        &path("compact-90x48"),
        &auth_header_for(assistant_id, "ceo_assistant"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for role in ["billing", "interpreter", "sales", "concierge"] {
        let user_id = seed_user(&pool, &tag, role).await;
        seed_patient_assignment(&pool, patient_uuid, user_id, admin_id).await;
        let (status, _) = bytes_request(
            &app,
            "GET",
            &path("sheet-70x37"),
            &auth_header_for(user_id, role),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}");
    }
    let other_pm = seed_user(&pool, &format!("{tag}-other"), "patient_manager").await;
    let (status, _) = bytes_request(
        &app,
        "GET",
        &path("sheet-70x37"),
        &auth_header_for(other_pm, "patient_manager"),
    )
    .await;
    assert!(
        status == StatusCode::FORBIDDEN || status == StatusCode::NOT_FOUND,
        "unassigned PM got {status}"
    );

    support::wait_until("patient label PDF audit", || async {
        let count: i64 = sqlx::query_scalar(
            r#"SELECT COUNT(*) FROM audit_log
               WHERE action = 'generate_patient_label'
                 AND entity_id = $1
                 AND context->>'output' = 'pdf'"#,
        )
        .bind(patient_uuid)
        .fetch_one(&pool)
        .await
        .unwrap();
        count >= 4
    })
    .await;
}

#[tokio::test]
async fn concierge_sees_medical_appointments_as_blocked_slots() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("concierge-blocked");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let concierge_bearer = auth_header_for(concierge_id, "concierge");

    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;

    let medical_id = seed_appointment_with_type(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Cardiology consultation",
        "confirmed",
        "2026-04-22",
        "medical",
        Some("Clinic room A"),
    )
    .await;
    let non_medical_id = seed_appointment_with_type(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Airport transfer",
        "planned",
        "2026-04-23",
        "non_medical",
        Some("Airport"),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/appointments?date_from=2026-04-01&date_to=2026-04-30",
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    let medical = items
        .iter()
        .find(|item| item["id"] == medical_id.to_string())
        .unwrap();
    assert_eq!(medical["title"], "Blocked medical slot");
    assert_eq!(medical["is_blocked"], true);
    assert!(medical["provider_name"].is_null());
    assert!(medical["location"].is_null());

    let non_medical = items
        .iter()
        .find(|item| item["id"] == non_medical_id.to_string())
        .unwrap();
    assert_eq!(non_medical["title"], "Airport transfer");
    assert_eq!(non_medical["is_blocked"], false);
    assert_eq!(non_medical["location"], "Airport");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{medical_id}"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["title"], "Blocked medical slot");
    assert_eq!(body["is_blocked"], true);
    assert!(body["provider_name"].is_null());
    assert!(body["notes"].is_null());
}

#[tokio::test]
async fn non_medical_appointment_bootstraps_concierge_checklists_tasks_and_reminders() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("concierge-bootstrap");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Austria").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let concierge_bearer = auth_header_for(concierge_id, "concierge");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "appointment_type": "non_medical",
            "title": "VIP hotel transfer",
            "date": "2026-05-01",
            "time_start": "11:00",
            "time_end": "12:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let appointment_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/checklist"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.len() >= 4);

    let open_item_id = items
        .iter()
        .find(|item| item["is_completed"] == false)
        .and_then(|item| item["id"].as_str())
        .unwrap()
        .to_string();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/checklist/{open_item_id}/complete"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/tasks?appointment_id={appointment_id}"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.iter().any(|item| {
        item["title"]
            .as_str()
            .unwrap_or_default()
            .contains("Coordinate concierge service")
    }));

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/reminders"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.iter().any(|item| {
        item["title"]
            .as_str()
            .unwrap_or_default()
            .contains("Upcoming concierge service")
    }));
}

#[tokio::test]
async fn concierge_preparation_is_due_ahead_of_the_service_and_skips_billing() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("concierge-lead-times");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Austria").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let service_date = (gmed_server::app_time::today() + chrono::Duration::days(20)).to_string();

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "appointment_type": "non_medical",
            "title": "Dinner at the restaurant",
            "date": service_date,
            "time_start": "19:30",
            "time_end": "21:30"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let appointment_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let reminder_lead: f64 = sqlx::query_scalar(
        r#"SELECT EXTRACT(EPOCH FROM (
               ((a.date + a.time_start) AT TIME ZONE 'Europe/Berlin') - r.remind_at
           ))::float8 / 3600
           FROM reminders r JOIN appointments a ON a.id = r.appointment_id
           WHERE a.id = $1 AND r.title LIKE 'Upcoming concierge service:%'"#,
    )
    .bind(appointment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(reminder_lead, 24.0);
    let prep_lead: f64 = sqlx::query_scalar(
        r#"SELECT EXTRACT(EPOCH FROM (
               ((a.date + a.time_start) AT TIME ZONE 'Europe/Berlin') - t.due_date
           ))::float8 / 3600
           FROM tasks t JOIN appointments a ON a.id = t.appointment_id
           WHERE a.id = $1 AND t.title LIKE 'Coordinate concierge service:%'"#,
    )
    .bind(appointment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(prep_lead, 2.0);

    // Billing is never reminded about an appointment it cannot open.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/reminders"),
        &pm_bearer,
        Some(json!({
            "user_id": billing_id,
            "title": "Prepare the dinner",
            "remind_at": format!("{service_date}T08:00:00Z"),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/reminders"),
        &pm_bearer,
        Some(json!({
            "user_id": concierge_id,
            "title": "Prepare the dinner",
            "remind_at": format!("{service_date}T08:00:00Z"),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[tokio::test]
async fn non_medical_appointment_bootstraps_concierge_service_record() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("concierge-service-bootstrap");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Spain").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let concierge_bearer = auth_header_for(concierge_id, "concierge");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "appointment_type": "non_medical",
            "title": "Airport transfer",
            "date": "2026-05-02",
            "time_start": "08:00",
            "time_end": "09:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let appointment_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/concierge-services?appointment_id={appointment_id}"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["title"], "Airport transfer");
    assert_eq!(items[0]["service_kind"], "transfer");
    assert_eq!(items[0]["billing_status"], "draft");
    assert_eq!(items[0]["assigned_concierge_id"], concierge_id.to_string());
}

#[tokio::test]
async fn patient_manager_can_create_weekly_recurring_appointment_series() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-appointment");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let title = format!("Recurring therapy {tag}");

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
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:00",
            "time_end": "10:00",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_until": "2026-05-25"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["series_created_count"], 4);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let rows = sqlx::query(
        r#"SELECT id, date, recurrence_series_id, recurrence_frequency, recurrence_interval,
                  recurrence_count, recurrence_index
           FROM appointments
           WHERE patient_id = $1
             AND title = $2
           ORDER BY date, recurrence_index"#,
    )
    .bind(patient_id)
    .bind(&title)
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(rows.len(), 4);
    let expected_dates = ["2026-05-04", "2026-05-11", "2026-05-18", "2026-05-25"];

    for (index, row) in rows.iter().enumerate() {
        let appointment_id: Uuid = row.try_get("id").unwrap();
        let recurrence_series_id: Option<Uuid> = row.try_get("recurrence_series_id").unwrap();
        let recurrence_frequency: Option<String> = row.try_get("recurrence_frequency").unwrap();
        let recurrence_interval: Option<i32> = row.try_get("recurrence_interval").unwrap();
        let recurrence_count: Option<i32> = row.try_get("recurrence_count").unwrap();
        let recurrence_index: i32 = row.try_get("recurrence_index").unwrap();
        let appointment_date = row
            .try_get::<chrono::NaiveDate, _>("date")
            .unwrap()
            .to_string();

        if index == 0 {
            assert_eq!(appointment_id, root_id);
        }
        assert_eq!(recurrence_series_id, Some(root_id));
        assert_eq!(recurrence_frequency.as_deref(), Some("weekly"));
        assert_eq!(recurrence_interval, Some(1));
        assert_eq!(recurrence_count, Some(4));
        assert_eq!(recurrence_index, index as i32);
        assert_eq!(appointment_date, expected_dates[index]);
    }

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{root_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["recurrence_frequency"], "weekly");
    assert_eq!(detail["recurrence_series_size"], 4);
    assert_eq!(detail["recurrence_index"], 0);

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments?search={tag}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = list_body.as_array().unwrap();
    assert_eq!(items.len(), 4);
    assert!(items.iter().all(|item| item["recurrence_series_size"] == 4));
}

#[tokio::test]
async fn patient_manager_can_reschedule_whole_recurring_appointment_series() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-appointment-update");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let title = format!("Recurring therapy {tag}");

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
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:00",
            "time_end": "10:00",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 3
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let updated_title = format!("Shifted recurring therapy {tag}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{root_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": Value::Null,
            "title": updated_title,
            "date": "2026-05-06",
            "time_start": "11:00",
            "time_end": "12:30",
            "location": "Telemedicine room 2",
            "recurrence_scope": "series"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["recurrence_scope"], "series");
    assert_eq!(body["affected_count"], 3);

    let rows = sqlx::query(
        r#"SELECT title, date, time_start, time_end, location, recurrence_index
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(rows.len(), 3);
    let expected_dates = ["2026-05-06", "2026-05-13", "2026-05-20"];
    for (index, row) in rows.iter().enumerate() {
        let appointment_date = row
            .try_get::<chrono::NaiveDate, _>("date")
            .unwrap()
            .to_string();
        let time_start = row
            .try_get::<Option<chrono::NaiveTime>, _>("time_start")
            .unwrap()
            .unwrap()
            .to_string();
        let time_end = row
            .try_get::<Option<chrono::NaiveTime>, _>("time_end")
            .unwrap()
            .unwrap()
            .to_string();
        let recurrence_index: i32 = row.try_get("recurrence_index").unwrap();

        assert_eq!(recurrence_index, index as i32);
        assert_eq!(row.try_get::<String, _>("title").unwrap(), updated_title);
        assert_eq!(appointment_date, expected_dates[index]);
        assert_eq!(time_start, "11:00:00");
        assert_eq!(time_end, "12:30:00");
        assert_eq!(
            row.try_get::<Option<String>, _>("location")
                .unwrap()
                .as_deref(),
            Some("Telemedicine room 2")
        );
    }
}

#[tokio::test]
async fn appointment_update_preserves_category_and_persists_recurrence_rule_edits() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-edit-roundtrip");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let title = format!("Recurring category {tag}");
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
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:00",
            "time_end": "10:00",
            "location": "Initial room",
            "category": "initial_category",
            "notes": "Initial note",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 3
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{root_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": Value::Null,
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:30",
            "time_end": "10:30",
            "recurrence_scope": "single"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{root_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["category"], "initial_category");
    assert_eq!(detail["notes"], "Initial note");
    assert_eq!(detail["location"], "Initial room");
    assert_eq!(detail["time_start"], "09:30");
    assert_eq!(detail["time_end"], "10:30");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{root_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": Value::Null,
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:30",
            "time_end": "10:30",
            "location": "Series room",
            "category": "updated_category",
            "notes": "Updated note",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 2,
            "recurrence_count": 4,
            "recurrence_until": Value::Null,
            "recurrence_scope": "series"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["recurrence_scope"], "series");
    assert_eq!(body["affected_count"], 4);
    assert_eq!(body["created_occurrence_count"], 1);

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{root_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["category"], "updated_category");
    assert_eq!(detail["notes"], "Updated note");
    assert_eq!(detail["location"], "Series room");
    assert_eq!(detail["recurrence_frequency"], "weekly");
    assert_eq!(detail["recurrence_interval"], 2);
    assert_eq!(detail["recurrence_count"], 4);
    assert_eq!(detail["recurrence_until"], "2026-06-15");
    assert_eq!(detail["recurrence_series_size"], 4);

    let rows = sqlx::query(
        r#"SELECT date, category, notes, location, recurrence_interval, recurrence_count
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 4);
    let expected_dates = ["2026-05-04", "2026-05-18", "2026-06-01", "2026-06-15"];
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(
            row.try_get::<chrono::NaiveDate, _>("date")
                .unwrap()
                .to_string(),
            expected_dates[index],
        );
        assert_eq!(
            row.try_get::<Option<String>, _>("category")
                .unwrap()
                .as_deref(),
            Some("updated_category"),
        );
        assert_eq!(
            row.try_get::<Option<String>, _>("notes")
                .unwrap()
                .as_deref(),
            Some("Updated note"),
        );
        assert_eq!(
            row.try_get::<Option<String>, _>("location")
                .unwrap()
                .as_deref(),
            Some("Series room"),
        );
        assert_eq!(
            row.try_get::<Option<i32>, _>("recurrence_interval")
                .unwrap(),
            Some(2)
        );
        assert_eq!(
            row.try_get::<Option<i32>, _>("recurrence_count").unwrap(),
            Some(4)
        );
    }
}

#[tokio::test]
async fn patient_manager_can_cancel_whole_recurring_appointment_series() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-appointment-cancel");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let title = format!("Recurring therapy {tag}");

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
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:00",
            "time_end": "10:00",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 4
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let rows = sqlx::query(
        r#"SELECT id, recurrence_index
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 4);
    let last_occurrence_id: Uuid = rows[3].try_get("id").unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{last_occurrence_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["recurrence_scope"], "single");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{root_id}/status"),
        &pm_bearer,
        Some(json!({
            "status": "cancelled",
            "recurrence_scope": "series"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["recurrence_scope"], "series");
    assert_eq!(body["affected_count"], 3);

    let status_rows = sqlx::query(
        r#"SELECT recurrence_index, status
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(status_rows.len(), 4);
    for row in status_rows.iter().take(3) {
        assert_eq!(row.try_get::<String, _>("status").unwrap(), "cancelled");
    }
    assert_eq!(
        status_rows[3].try_get::<String, _>("status").unwrap(),
        "completed"
    );
}

#[tokio::test]
async fn patient_manager_can_confirm_whole_recurring_appointment_series() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-appointment-confirm");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let title = format!("Recurring therapy {tag}");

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
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:00",
            "time_end": "10:00",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 3
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{root_id}/status"),
        &pm_bearer,
        Some(json!({
            "status": "confirmed",
            "recurrence_scope": "series"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["recurrence_scope"], "series");
    assert_eq!(body["status"], "confirmed");
    assert_eq!(body["affected_count"], 3);

    let status_rows = sqlx::query(
        r#"SELECT status
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(status_rows.len(), 3);
    assert!(
        status_rows
            .iter()
            .all(|row| row.try_get::<String, _>("status").unwrap() == "confirmed")
    );
}

#[tokio::test]
async fn patient_manager_can_reschedule_this_and_following_occurrences() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-appointment-following-update");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let title = format!("Recurring therapy {tag}");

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
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:00",
            "time_end": "10:00",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 4
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let rows = sqlx::query(
        r#"SELECT id, recurrence_index
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 4);
    let second_occurrence_id: Uuid = rows[1].try_get("id").unwrap();

    let updated_title = format!("Adjusted from midpoint {tag}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{second_occurrence_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": Value::Null,
            "title": updated_title,
            "date": "2026-05-13",
            "time_start": "14:00",
            "time_end": "15:00",
            "location": "Recovery room 5",
            "recurrence_scope": "following"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["recurrence_scope"], "following");
    assert_eq!(body["affected_count"], 3);
    assert_eq!(body["split_performed"], true);

    let original_rows = sqlx::query(
        r#"SELECT recurrence_index, recurrence_count, recurrence_until, title, date
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(original_rows.len(), 1);
    assert_eq!(
        original_rows[0]
            .try_get::<i32, _>("recurrence_index")
            .unwrap(),
        0
    );
    assert_eq!(
        original_rows[0]
            .try_get::<Option<i32>, _>("recurrence_count")
            .unwrap(),
        Some(1)
    );
    assert_eq!(
        original_rows[0]
            .try_get::<Option<chrono::NaiveDate>, _>("recurrence_until")
            .unwrap()
            .unwrap()
            .to_string(),
        "2026-05-04"
    );

    let updated_rows = sqlx::query(
        r#"SELECT recurrence_index, recurrence_count, recurrence_until, title, date, time_start, time_end, location
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(second_occurrence_id)
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(updated_rows.len(), 3);
    let expected_dates = ["2026-05-13", "2026-05-20", "2026-05-27"];
    for (offset, row) in updated_rows.iter().enumerate() {
        assert_eq!(row.try_get::<String, _>("title").unwrap(), updated_title);
        assert_eq!(
            row.try_get::<i32, _>("recurrence_index").unwrap(),
            offset as i32
        );
        assert_eq!(
            row.try_get::<Option<i32>, _>("recurrence_count").unwrap(),
            Some(3)
        );
        assert_eq!(
            row.try_get::<Option<chrono::NaiveDate>, _>("recurrence_until")
                .unwrap()
                .unwrap()
                .to_string(),
            "2026-05-27"
        );
        assert_eq!(
            row.try_get::<chrono::NaiveDate, _>("date")
                .unwrap()
                .to_string(),
            expected_dates[offset]
        );
        assert_eq!(
            row.try_get::<Option<chrono::NaiveTime>, _>("time_start")
                .unwrap()
                .unwrap()
                .to_string(),
            "14:00:00"
        );
        assert_eq!(
            row.try_get::<Option<chrono::NaiveTime>, _>("time_end")
                .unwrap()
                .unwrap()
                .to_string(),
            "15:00:00"
        );
        assert_eq!(
            row.try_get::<Option<String>, _>("location")
                .unwrap()
                .as_deref(),
            Some("Recovery room 5")
        );
    }

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{second_occurrence_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        detail_body["recurrence_parent_series_id"].as_str(),
        Some(root_id.to_string().as_str())
    );
    assert_eq!(
        detail_body["recurrence_split_from_appointment_id"].as_str(),
        Some(second_occurrence_id.to_string().as_str())
    );
    assert_eq!(detail_body["recurrence_split_from_index"], 1);
    assert_eq!(
        detail_body["recurring_scope_preview"]
            .as_array()
            .map(|items| items.len()),
        Some(3)
    );
}

#[tokio::test]
async fn patient_manager_can_edit_whole_series_recurrence_rule() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-appointment-series-rule");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let title = format!("Recurring therapy {tag}");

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
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:00",
            "time_end": "10:00",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 4
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{root_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": Value::Null,
            "title": format!("Reshaped recurring therapy {tag}"),
            "date": "2026-05-06",
            "time_start": "11:00",
            "time_end": "12:00",
            "location": "Series room",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 2,
            "recurrence_count": 5,
            "recurrence_until": Value::Null,
            "recurrence_scope": "series"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["recurrence_scope"], "series");
    assert_eq!(body["created_occurrence_count"], 1);

    let rows = sqlx::query(
        r#"SELECT date, time_start, time_end, recurrence_index, recurrence_count, recurrence_until, recurrence_interval
           FROM appointments
           WHERE recurrence_series_id = $1
             AND status = 'planned'
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();

    let expected_dates = [
        "2026-05-06",
        "2026-05-20",
        "2026-06-03",
        "2026-06-17",
        "2026-07-01",
    ];
    assert_eq!(rows.len(), expected_dates.len());
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(
            row.try_get::<chrono::NaiveDate, _>("date")
                .unwrap()
                .to_string(),
            expected_dates[index]
        );
        assert_eq!(
            row.try_get::<i32, _>("recurrence_index").unwrap(),
            index as i32
        );
        assert_eq!(
            row.try_get::<Option<i32>, _>("recurrence_count").unwrap(),
            Some(5)
        );
        assert_eq!(
            row.try_get::<Option<i32>, _>("recurrence_interval")
                .unwrap(),
            Some(2)
        );
        assert_eq!(
            row.try_get::<Option<chrono::NaiveDate>, _>("recurrence_until")
                .unwrap()
                .unwrap()
                .to_string(),
            "2026-07-01"
        );
        assert_eq!(
            row.try_get::<Option<chrono::NaiveTime>, _>("time_start")
                .unwrap()
                .unwrap()
                .to_string(),
            "11:00:00"
        );
        assert_eq!(
            row.try_get::<Option<chrono::NaiveTime>, _>("time_end")
                .unwrap()
                .unwrap()
                .to_string(),
            "12:00:00"
        );
    }
}

#[tokio::test]
async fn patient_manager_can_reshape_whole_series_without_self_conflict() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-appointment-series-self-conflict");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let title = format!("Recurring therapy {tag}");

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
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:00",
            "time_end": "10:00",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_until": "2026-05-18"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{root_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": Value::Null,
            "title": format!("Reshaped recurring therapy {tag}"),
            "date": "2026-05-04",
            "time_start": "09:00",
            "time_end": "10:00",
            "location": "Clinic Berlin",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 2,
            "recurrence_count": 4,
            "recurrence_until": Value::Null,
            "recurrence_scope": "series"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["recurrence_scope"], "series");
    assert_eq!(body["affected_count"], 4);
    assert_eq!(body["created_occurrence_count"], 1);

    let rows = sqlx::query(
        r#"SELECT date, recurrence_index, recurrence_count, recurrence_interval, recurrence_until, status
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();

    let expected_dates = ["2026-05-04", "2026-05-18", "2026-06-01", "2026-06-15"];
    assert_eq!(rows.len(), expected_dates.len());
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(
            row.try_get::<chrono::NaiveDate, _>("date")
                .unwrap()
                .to_string(),
            expected_dates[index]
        );
        assert_eq!(
            row.try_get::<i32, _>("recurrence_index").unwrap(),
            index as i32
        );
        assert_eq!(
            row.try_get::<Option<i32>, _>("recurrence_count").unwrap(),
            Some(4)
        );
        assert_eq!(
            row.try_get::<Option<i32>, _>("recurrence_interval")
                .unwrap(),
            Some(2)
        );
        assert_eq!(
            row.try_get::<Option<chrono::NaiveDate>, _>("recurrence_until")
                .unwrap()
                .unwrap()
                .to_string(),
            "2026-06-15"
        );
        assert_ne!(row.try_get::<String, _>("status").unwrap(), "cancelled");
    }
}

#[tokio::test]
async fn patient_manager_can_cancel_this_and_following_occurrences() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-appointment-following-cancel");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let title = format!("Recurring therapy {tag}");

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
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:00",
            "time_end": "10:00",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 4
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let rows = sqlx::query(
        r#"SELECT id, recurrence_index
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 4);
    let third_occurrence_id: Uuid = rows[2].try_get("id").unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{third_occurrence_id}/status"),
        &pm_bearer,
        Some(json!({
            "status": "cancelled",
            "recurrence_scope": "following"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["recurrence_scope"], "following");
    assert_eq!(body["affected_count"], 2);
    assert_eq!(body["split_performed"], true);

    let original_rows = sqlx::query(
        r#"SELECT recurrence_index, recurrence_count, recurrence_until, status
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(original_rows.len(), 2);
    assert_eq!(
        original_rows[0].try_get::<String, _>("status").unwrap(),
        "planned"
    );
    assert_eq!(
        original_rows[1].try_get::<String, _>("status").unwrap(),
        "planned"
    );
    assert_eq!(
        original_rows[1]
            .try_get::<Option<i32>, _>("recurrence_count")
            .unwrap(),
        Some(2)
    );
    assert_eq!(
        original_rows[1]
            .try_get::<Option<chrono::NaiveDate>, _>("recurrence_until")
            .unwrap()
            .unwrap()
            .to_string(),
        "2026-05-11"
    );

    let split_rows = sqlx::query(
        r#"SELECT recurrence_index, recurrence_count, recurrence_until, status
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(third_occurrence_id)
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(split_rows.len(), 2);
    assert_eq!(
        split_rows[0].try_get::<String, _>("status").unwrap(),
        "cancelled"
    );
    assert_eq!(
        split_rows[1].try_get::<String, _>("status").unwrap(),
        "cancelled"
    );
    assert_eq!(
        split_rows[1]
            .try_get::<Option<i32>, _>("recurrence_count")
            .unwrap(),
        Some(2)
    );
    assert_eq!(
        split_rows[1]
            .try_get::<Option<chrono::NaiveDate>, _>("recurrence_until")
            .unwrap()
            .unwrap()
            .to_string(),
        "2026-05-25"
    );
}

#[tokio::test]
async fn patient_manager_can_trim_following_series_via_recurrence_rule() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-appointment-following-rule");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let title = format!("Recurring therapy {tag}");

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
            "title": title,
            "date": "2026-05-04",
            "time_start": "09:00",
            "time_end": "10:00",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 4
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let rows = sqlx::query(
        r#"SELECT id
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let second_occurrence_id: Uuid = rows[1].try_get("id").unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{second_occurrence_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": Value::Null,
            "title": format!("Trimmed tail {tag}"),
            "date": "2026-05-11",
            "time_start": "13:00",
            "time_end": "14:00",
            "location": "Tail room",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 2,
            "recurrence_until": Value::Null,
            "recurrence_scope": "following"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["recurrence_scope"], "following");
    assert_eq!(body["split_performed"], true);
    assert_eq!(body["created_occurrence_count"], 0);
    let archived_series_id =
        Uuid::parse_str(body["archived_tail_series_id"].as_str().unwrap()).unwrap();

    let active_tail_rows = sqlx::query(
        r#"SELECT status, recurrence_index, recurrence_count, recurrence_until
           FROM appointments
           WHERE recurrence_series_id = $1
             AND status = 'planned'
           ORDER BY recurrence_index"#,
    )
    .bind(second_occurrence_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(active_tail_rows.len(), 2);
    assert_eq!(
        active_tail_rows[1]
            .try_get::<Option<i32>, _>("recurrence_count")
            .unwrap(),
        Some(2)
    );
    assert_eq!(
        active_tail_rows[1]
            .try_get::<Option<chrono::NaiveDate>, _>("recurrence_until")
            .unwrap()
            .unwrap()
            .to_string(),
        "2026-05-18"
    );

    let archived_rows = sqlx::query(
        r#"SELECT status, recurrence_index, recurrence_count, recurrence_until, recurrence_parent_series_id
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(archived_series_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(archived_rows.len(), 1);
    assert_eq!(
        archived_rows[0].try_get::<String, _>("status").unwrap(),
        "cancelled"
    );
    assert_eq!(
        archived_rows[0]
            .try_get::<Option<Uuid>, _>("recurrence_parent_series_id")
            .unwrap(),
        Some(second_occurrence_id)
    );
}

#[tokio::test]
async fn recurring_appointment_detail_exposes_scope_checklist_blockers() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-appointment-scope-preview");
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
            "title": format!("Recurring checklist preview {tag}"),
            "date": "2026-06-01",
            "time_start": "10:00",
            "time_end": "11:00",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 3
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let rows = sqlx::query(
        r#"SELECT id
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    let blocking_occurrence_id: Uuid = rows[2].try_get("id").unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{blocking_occurrence_id}/checklist"),
        &pm_bearer,
        Some(json!({
            "phase": "followup",
            "item_text": "Collect final findings"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{root_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let preview = detail_body["recurring_scope_preview"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(preview.len(), 3);
    assert!(preview.iter().any(|item| {
        item["id"] == blocking_occurrence_id.to_string()
            && item["recurrence_index"] == 2
            && item["open_checklist_count"] == 1
    }));
}

#[tokio::test]
async fn recurring_appointment_detail_exposes_lineage_history_metrics() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-appointment-lineage-history");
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
            "title": format!("Recurring lineage {tag}"),
            "date": "2026-06-01",
            "time_start": "10:00",
            "time_end": "11:00",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 4
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let rows = sqlx::query(
        r#"SELECT id
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let second_occurrence_id: Uuid = rows[1].try_get("id").unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{second_occurrence_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": Value::Null,
            "title": format!("Recurring lineage split {tag}"),
            "date": "2026-06-10",
            "time_start": "13:00",
            "time_end": "14:00",
            "location": "Lineage room",
            "recurrence_scope": "following"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["split_performed"], true);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{second_occurrence_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": Value::Null,
            "title": format!("Recurring lineage trimmed {tag}"),
            "date": "2026-06-10",
            "time_start": "13:00",
            "time_end": "14:00",
            "location": "Lineage room",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 2,
            "recurrence_until": Value::Null,
            "recurrence_scope": "series"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let archived_tail_series_id =
        Uuid::parse_str(body["archived_tail_series_id"].as_str().unwrap()).unwrap();

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{second_occurrence_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let lineage = detail_body["recurring_lineage_history"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(lineage.len(), 3);
    assert!(lineage.iter().any(|item| {
        item["series_id"] == root_id.to_string()
            && item["relation"] == "ancestor"
            && item["total_occurrences"] == 1
    }));
    assert!(lineage.iter().any(|item| {
        item["series_id"] == second_occurrence_id.to_string()
            && item["relation"] == "current"
            && item["total_occurrences"] == 2
            && item["active_occurrences"] == 2
    }));
    assert!(lineage.iter().any(|item| {
        item["series_id"] == archived_tail_series_id.to_string()
            && item["relation"] == "descendant"
            && item["cancelled_occurrences"] == 1
    }));
}

#[tokio::test]
async fn appointment_schedule_exclusion_constraints_block_overlapping_patient_slots() {
    let Some((_app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-exclusion");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;

    seed_appointment_slot(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Anchor slot",
        "planned",
        "2026-08-04",
        "medical",
        Some("09:00"),
        Some("10:00"),
        None,
    )
    .await;

    let result = sqlx::query(
        r#"INSERT INTO appointments (
                patient_id, provider_id, doctor_id, appointment_type, title, date,
                time_start, time_end, status, created_by
           ) VALUES (
                $1, $2, $3, 'medical', $4, $5,
                $6, $7, 'planned', $8
           )"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind("Overlapping slot")
    .bind(parse_date("2026-08-04"))
    .bind(chrono::NaiveTime::parse_from_str("09:30", "%H:%M").expect("valid overlap start"))
    .bind(chrono::NaiveTime::parse_from_str("10:30", "%H:%M").expect("valid overlap end"))
    .bind(admin_id)
    .execute(&pool)
    .await;

    match result {
        Err(sqlx::Error::Database(db_error)) => {
            assert_eq!(db_error.code().as_deref(), Some("23P01"));
            assert_eq!(
                db_error.constraint(),
                Some("appointments_patient_schedule_excl")
            );
        }
        other => panic!("expected exclusion violation, got {other:?}"),
    }
}

#[tokio::test]
async fn assign_interpreter_creates_patient_assignment_idempotently() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("assign-reminder");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    // An upcoming visit: the booking link lasts until 14 days after it.
    let visit_date = (gmed_server::app_time::today() + chrono::Duration::days(5)).to_string();
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Appointment {tag}"),
        "confirmed",
        &visit_date,
    )
    .await;

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": interpreter_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": interpreter_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let active_booking_links: i64 = sqlx::query_scalar(
        r#"SELECT count(*)
           FROM patient_assignments
           WHERE patient_id = $1
             AND user_id = $2
             AND source = 'interpreter_booking'
             AND revoked_at IS NULL"#,
    )
    .bind(patient_id)
    .bind(interpreter_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active_booking_links, 1);
}

#[tokio::test]
async fn teamlead_can_assign_interpreter_for_assigned_patient() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("teamlead-assign-interpreter");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let teamlead_id = seed_user(&pool, &tag, "teamlead_interpreter").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;

    seed_patient_assignment(&pool, patient_id, teamlead_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Appointment {tag}"),
        "confirmed",
        "2026-05-09",
    )
    .await;

    let teamlead_bearer = auth_header_for(teamlead_id, "teamlead_interpreter");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/assign-interpreter"),
        &teamlead_bearer,
        Some(json!({ "interpreter_id": interpreter_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn reminders_can_be_created_by_pm_and_completed_by_assignee() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("reminder-flow");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Appointment {tag}"),
        "confirmed",
        "2026-04-25",
    )
    .await;
    // The reminder goes to the interpreter who runs the visit: an interpreter
    // only linked to the patient does not reach the appointment.
    sqlx::query("UPDATE appointments SET interpreter_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(interpreter_id)
        .execute(&pool)
        .await
        .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/reminders"),
        &pm_bearer,
        Some(json!({
            "user_id": interpreter_id,
            "remind_at": "2026-04-24T12:00:00+00:00",
            "title": "Bring prep medication",
            "description": "Check colonoscopy prep before visit"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let reminder_id = body["id"].as_str().unwrap().to_string();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/reminders/{reminder_id}/complete"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/reminders"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    let completed = items.iter().find(|item| item["id"] == reminder_id).unwrap();
    assert_eq!(completed["is_completed"], true);
}

#[tokio::test]
async fn reminder_recipients_must_be_able_to_work_on_the_appointment() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("reminder-recipients");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    let booked_interpreter = seed_user(&pool, &format!("{tag}-booked"), "interpreter").await;
    let other_interpreter = seed_user(&pool, &format!("{tag}-other"), "interpreter").await;
    let assigned_concierge = seed_user(&pool, &format!("{tag}-c1"), "concierge").await;
    let unassigned_concierge = seed_user(&pool, &format!("{tag}-c2"), "concierge").await;
    let billing = seed_user(&pool, &format!("{tag}-billing"), "billing").await;
    let assistant = seed_user(&pool, &format!("{tag}-assistant"), "ceo_assistant").await;
    for user_id in [
        pm_id,
        booked_interpreter,
        other_interpreter,
        assigned_concierge,
    ] {
        seed_patient_assignment(&pool, patient_id, user_id, admin_id).await;
    }
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Visit {tag}"),
        "confirmed",
        "2026-11-02",
    )
    .await;
    sqlx::query(
        "UPDATE appointments SET interpreter_id = $2, interpreter_response = 'accepted' WHERE id = $1",
    )
    .bind(appointment_id)
    .bind(booked_interpreter)
    .execute(&pool)
    .await
    .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let remind = |user_id: Uuid| {
        let app = app.clone();
        let bearer = pm_bearer.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/appointments/{appointment_id}/reminders"),
                &bearer,
                Some(json!({
                    "user_id": user_id,
                    "remind_at": "2026-11-01T08:00:00Z",
                    "title": "Prepare the visit"
                })),
            )
            .await
        }
    };

    let (status, body) = remind(booked_interpreter).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = remind(assigned_concierge).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // Linked to the patient but not booked on this visit: the interpreter
    // could neither see nor complete the reminder.
    let (status, body) = remind(other_interpreter).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["message"],
        "An interpreter can only be reminded of an appointment they are booked on"
    );
    let (status, body) = remind(unassigned_concierge).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["message"],
        "The selected user has no access to this appointment or its patient"
    );
    // Billing has no appointments.view: it could neither see nor complete a
    // reminder about this medical visit (it learns about it through the
    // billing handoff).
    let (status, body) = remind(billing).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["message"],
        "This role does not take part in this appointment's preparation"
    );
    assert_eq!(body["error"], "reminder_role_not_involved");
    // The CEO assistant is an active user but read-only: the same reason, not
    // "must be an active user" (QA C-11).
    let (status, body) = remind(assistant).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "reminder_role_not_involved");
    // Somebody who is no active staff member at all.
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(unassigned_concierge)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = remind(unassigned_concierge).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "reminder_target_inactive");

    // A declined booking no longer counts.
    sqlx::query("UPDATE appointments SET interpreter_response = 'declined' WHERE id = $1")
        .bind(appointment_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = remind(booked_interpreter).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let stored: Vec<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM reminders WHERE appointment_id = $1 ORDER BY created_at",
    )
    .bind(appointment_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(stored, vec![booked_interpreter, assigned_concierge]);
}

#[tokio::test]
async fn patient_manager_can_log_and_close_appointment_communication() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-communication");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Appointment {tag}"),
        "confirmed",
        "2026-05-01",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/communications"),
        &pm_bearer,
        Some(json!({
            "target_type": "doctor",
            "direction": "outbound",
            "channel": "email",
            "status": "sent",
            "subject": "Request Arztbrief",
            "message": "Please send the post-visit findings and recommendations.",
            "contact_name": "Dr. Weber",
            "due_at": "2026-05-03T09:00:00+00:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let communication_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/communications"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], communication_id);
    assert_eq!(items[0]["target_type"], "doctor");
    assert_eq!(items[0]["status"], "sent");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/communications/{communication_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "closed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/communications"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let item = body.as_array().unwrap().first().unwrap();
    assert_eq!(item["status"], "closed");
    assert!(item["closed_at"].as_str().unwrap_or_default().contains('T'));
}

#[tokio::test]
async fn assigned_interpreter_can_view_appointment_communications() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("communication-interpreter");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Appointment {tag}"),
        "confirmed",
        "2026-05-02",
    )
    .await;

    sqlx::query("UPDATE appointments SET interpreter_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(interpreter_id)
        .execute(&pool)
        .await
        .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/communications"),
        &pm_bearer,
        Some(json!({
            "target_type": "clinic",
            "direction": "outbound",
            "channel": "phone",
            "status": "sent",
            "subject": "Confirm arrival slot"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/communications"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["subject"], "Confirm arrival slot");
}

#[tokio::test]
async fn concierge_cannot_access_communications_for_blocked_medical_slots() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("communication-blocked");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Appointment {tag}"),
        "confirmed",
        "2026-05-03",
    )
    .await;

    sqlx::query("UPDATE appointments SET owner_user_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(concierge_id)
        .execute(&pool)
        .await
        .unwrap();

    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}/communications"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["message"],
        "Blocked medical slots do not expose communication details"
    );
}

#[tokio::test]
async fn concierge_sees_only_own_reminders_on_blocked_medical_slots() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("reminders-blocked");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;

    let medical_id = seed_appointment_with_type(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        "Oncology second opinion",
        "confirmed",
        "2026-05-04",
        "medical",
        Some("Clinic room B"),
    )
    .await;
    let non_medical_id = seed_appointment_with_type(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        "Opera tickets",
        "confirmed",
        "2026-05-05",
        "non_medical",
        None,
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    for (appointment_id, user_id, title) in [
        (medical_id, pm_id, "Bring the MRI CD for the oncologist"),
        (medical_id, concierge_id, "Car at the clinic entrance"),
        (non_medical_id, pm_id, "Confirm the opera seats"),
    ] {
        let (status, _) = json_request(
            &app,
            "POST",
            &format!("/api/v1/appointments/{appointment_id}/reminders"),
            &pm_bearer,
            Some(json!({
                "user_id": user_id,
                "remind_at": "2026-05-03T08:00:00Z",
                "title": title,
                "description": "Synthetic reminder"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "reminder: {title}");
    }

    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{medical_id}/reminders"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let titles: Vec<&str> = body
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, vec!["Car at the clinic entrance"]);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{non_medical_id}/reminders"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["title"], "Confirm the opera seats");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{medical_id}/reminders"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn ceo_can_load_and_manage_appointment_workflow_resources() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-it-admin-workflow");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Appointment {tag}"),
        "confirmed",
        "2026-08-10",
    )
    .await;
    let bearer = auth_header_for(admin_id, "ceo");

    for path in [
        format!("/api/v1/appointments/{appointment_id}/checklist"),
        format!("/api/v1/appointments/{appointment_id}/reminders"),
        format!("/api/v1/appointments/{appointment_id}/communications"),
        format!("/api/v1/appointments/{appointment_id}/report"),
    ] {
        let (status, _) = json_request(&app, "GET", &path, &bearer, None).await;
        assert_eq!(status, StatusCode::OK, "failed endpoint: {path}");
    }

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/status"),
        &bearer,
        Some(json!({ "status": "in_progress" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/reminders"),
        &bearer,
        Some(json!({
            "user_id": pm_id,
            "remind_at": "2026-08-10T12:00:00Z",
            "title": "CEO workflow reminder"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let reminder_id = body["id"].as_str().expect("reminder id");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/reminders/{reminder_id}/complete"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn attention_endpoint_flags_past_visit_with_unprocessed_follow_up() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("attention-past");
    let today = gmed_server::app_time::today();
    let appointment_date = (today - chrono::Days::new(1)).to_string();
    let reminder_at = format!("{}T08:00:00+00:00", today - chrono::Days::new(1));

    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Appointment {tag}"),
        "confirmed",
        &appointment_date,
    )
    .await;

    sqlx::query(
        "UPDATE appointments
         SET interpreter_id = $2, interpreter_response = 'pending'
         WHERE id = $1",
    )
    .bind(appointment_id)
    .bind(interpreter_id)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        r#"INSERT INTO reminders (appointment_id, user_id, remind_at, title)
           VALUES ($1, $2, $3, $4)"#,
    )
    .bind(appointment_id)
    .bind(pm_id)
    .bind(parse_utc_datetime(&reminder_at))
    .bind("Post-visit follow-up")
    .execute(&pool)
    .await
    .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/meta/attention?patient_id={patient_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    let reasons = items[0]["reasons"].as_array().unwrap();
    assert!(
        reasons
            .iter()
            .any(|item| item == "Past visit is still not closed")
    );
    assert!(
        reasons
            .iter()
            .any(|item| item == "Interpreter report or approval is still pending")
    );
    assert!(
        reasons
            .iter()
            .any(|item| item == "1 reminder(s) are overdue")
    );
}

#[tokio::test]
async fn attention_endpoint_flags_upcoming_slot_with_preparation_gaps() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("attention-upcoming");
    let appointment_date = (gmed_server::app_time::today() + chrono::Days::new(1)).to_string();

    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Appointment {tag}"),
        "confirmed",
        &appointment_date,
    )
    .await;

    sqlx::query(
        "UPDATE appointments
         SET interpreter_id = $2, interpreter_response = 'pending'
         WHERE id = $1",
    )
    .bind(appointment_id)
    .bind(interpreter_id)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        r#"INSERT INTO appointment_checklists (appointment_id, phase, item_text, sort_order)
           VALUES ($1, 'preparation', 'Confirm clinic file transfer', 1)"#,
    )
    .bind(appointment_id)
    .execute(&pool)
    .await
    .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/meta/attention?patient_id={patient_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    let reasons = items[0]["reasons"].as_array().unwrap();
    assert!(reasons.iter().any(|item| {
        item.as_str()
            .unwrap_or_default()
            .contains("preparation or follow-up checklist item")
    }));
    assert!(
        reasons
            .iter()
            .any(|item| item == "Interpreter confirmation is still pending")
    );
}

#[tokio::test]
async fn attention_endpoint_excludes_resolved_completed_visits() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("attention-resolved");
    let appointment_date = (gmed_server::app_time::today() - chrono::Days::new(2)).to_string();

    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Appointment {tag}"),
        "completed",
        &appointment_date,
    )
    .await;

    sqlx::query(
        "UPDATE appointments
         SET interpreter_id = $2, interpreter_response = 'accepted'
         WHERE id = $1",
    )
    .bind(appointment_id)
    .bind(interpreter_id)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        r#"INSERT INTO interpreter_reports (
                appointment_id, interpreter_id, hours, report_text, approval_status,
                approved_by, approved_at
           ) VALUES (
                $1, $2, 2.0, 'done', 'approved', $3, now()
           )"#,
    )
    .bind(appointment_id)
    .bind(interpreter_id)
    .bind(pm_id)
    .execute(&pool)
    .await
    .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/meta/attention?patient_id={patient_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.is_empty());
}

#[tokio::test]
async fn attention_endpoint_keeps_overdue_follow_up_after_appointment_completion() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("attention-completed-overdue");
    let today = gmed_server::app_time::today();
    let appointment_date = (today - chrono::Days::new(3)).to_string();
    let reminder_at = format!("{}T08:00:00+00:00", today - chrono::Days::new(1));
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Appointment {tag}"),
        "completed",
        &appointment_date,
    )
    .await;
    sqlx::query(
        r#"INSERT INTO reminders (appointment_id, user_id, remind_at, title)
           VALUES ($1, $2, $3, 'Post-completion follow-up')"#,
    )
    .bind(appointment_id)
    .bind(pm_id)
    .bind(parse_utc_datetime(&reminder_at))
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/meta/attention?patient_id={patient_id}"),
        &auth_header_for(pm_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let item = body
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item["id"] == appointment_id.to_string())
        })
        .expect("completed appointment with overdue follow-up remains actionable");
    assert!(
        item["reason_details"]
            .as_array()
            .unwrap()
            .iter()
            .any(|reason| {
                reason["key"] == "appointments_attention_reason_overdue_reminders_count"
            })
    );
}

#[tokio::test]
async fn attention_endpoint_does_not_treat_future_follow_up_as_overdue_work() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("attention-future-follow-up");
    let today = gmed_server::app_time::today();
    let appointment_date = (today - chrono::Days::new(1)).to_string();
    let reminder_at = format!("{}T08:00:00+00:00", today + chrono::Days::new(7));
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Appointment {tag}"),
        "confirmed",
        &appointment_date,
    )
    .await;
    sqlx::query(
        r#"INSERT INTO reminders (appointment_id, user_id, remind_at, title)
           VALUES ($1, $2, $3, 'Planned future follow-up')"#,
    )
    .bind(appointment_id)
    .bind(pm_id)
    .bind(parse_utc_datetime(&reminder_at))
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/meta/attention?patient_id={patient_id}"),
        &auth_header_for(pm_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let item = body
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item["id"] == appointment_id.to_string())
        })
        .expect("past unclosed appointment remains actionable");
    assert!(
        !item["reason_details"]
            .as_array()
            .unwrap()
            .iter()
            .any(|reason| {
                reason["key"] == "appointments_attention_reason_active_reminders_count"
                    || reason["key"] == "appointments_attention_reason_overdue_reminders_count"
            })
    );
}

#[tokio::test]
async fn appointment_completion_is_blocked_when_checklist_items_remain_open() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-complete-gate");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        "Checklist-blocked visit",
        "confirmed",
        "2026-05-10",
    )
    .await;

    sqlx::query(
        r#"INSERT INTO appointment_checklists (appointment_id, phase, item_text, sort_order)
           VALUES ($1, 'followup', 'Send discharge summary to patient', 1)"#,
    )
    .bind(appointment_id)
    .execute(&pool)
    .await
    .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("open checklist")
    );
    // The refusal names the open items (QA 2026-11-11 L2).
    assert_eq!(body["code"], "appointment_completion_open_checklist");
    assert_eq!(
        body["open_checklist_items"][0]["item_text"],
        "Send discharge summary to patient"
    );
    assert_eq!(
        body["open_checklist_items"][0]["appointment_id"],
        appointment_id.to_string()
    );
}

fn berlin_today() -> chrono::NaiveDate {
    gmed_server::app_time::today()
}

async fn appointment_status(pool: &PgPool, appointment_id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM appointments WHERE id = $1")
        .bind(appointment_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn appointment_completion_opens_on_the_appointment_date() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-complete-date-gate");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let today = berlin_today();
    let future_date = (today + chrono::Duration::days(10)).to_string();
    let future_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Future visit {tag}"),
        "planned",
        &future_date,
    )
    .await;
    let status_path = format!("/api/v1/appointments/{future_id}/status");

    // Statuses other than completed still move a future appointment forward.
    for next in ["confirmed", "in_progress"] {
        let (status, body) = json_request(
            &app,
            "POST",
            &status_path,
            &pm_bearer,
            Some(json!({ "status": next })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{next}: {body}");
        assert_eq!(appointment_status(&pool, future_id).await, next);
    }

    let (status, body) = json_request(
        &app,
        "POST",
        &status_path,
        &pm_bearer,
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "appointment_completion_before_date");
    assert_eq!(body["appointment_id"], future_id.to_string());
    assert_eq!(body["appointment_date"], future_date);
    assert_eq!(body["today"], today.to_string());
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("before its date"),
        "{body}"
    );
    assert_eq!(appointment_status(&pool, future_id).await, "in_progress");
    let billed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM order_leistungen WHERE source_medical_appointment_id = $1",
    )
    .bind(future_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(billed, 0);

    // Cancelling a future appointment stays possible.
    let (status, body) = json_request(
        &app,
        "POST",
        &status_path,
        &pm_bearer,
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(appointment_status(&pool, future_id).await, "cancelled");

    // Same-day completion is allowed.
    let today_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Same-day visit {tag}"),
        "confirmed",
        &today.to_string(),
    )
    .await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{today_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(appointment_status(&pool, today_id).await, "completed");
}

#[tokio::test]
async fn reported_appointments_cannot_be_moved_to_a_future_date() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-reported-reschedule");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let today = berlin_today();
    let yesterday = (today - chrono::Duration::days(1)).to_string();
    let future_date = (today + chrono::Duration::days(5)).to_string();
    let update_body = |date: &str| {
        json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": Value::Null,
            "title": format!("Visit {tag}"),
            "date": date,
            "time_start": "09:00",
            "time_end": "10:00",
        })
    };

    // Completed appointments keep the existing rule: no rescheduling at all.
    let completed_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Completed visit {tag}"),
        "completed",
        &(today - chrono::Duration::days(3)).to_string(),
    )
    .await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{completed_id}/update"),
        &pm_bearer,
        Some(update_body(&future_date)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // An in-progress appointment with a submitted interpreter report counts as
    // delivered: it may not move to a day that has not come yet.
    let reported_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Reported visit {tag}"),
        "in_progress",
        &today.to_string(),
    )
    .await;
    sqlx::query(
        r#"INSERT INTO interpreter_reports (appointment_id, interpreter_id, hours, report_text)
           VALUES ($1, $2, 1.5, 'Interpreted the consultation')"#,
    )
    .bind(reported_id)
    .bind(interpreter_id)
    .execute(&pool)
    .await
    .unwrap();
    let reported_path = format!("/api/v1/appointments/{reported_id}/update");
    let (status, body) = json_request(
        &app,
        "POST",
        &reported_path,
        &pm_bearer,
        Some(update_body(&future_date)),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "appointment_reported_future_date");
    let stored_date: chrono::NaiveDate =
        sqlx::query_scalar("SELECT date FROM appointments WHERE id = $1")
            .bind(reported_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored_date, today);

    // Correcting a reported appointment within the past stays possible.
    let (status, body) = json_request(
        &app,
        "POST",
        &reported_path,
        &pm_bearer,
        Some(update_body(&yesterday)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // A planned appointment can still be moved into the future.
    let planned_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Planned visit {tag}"),
        "planned",
        &(today - chrono::Duration::days(2)).to_string(),
    )
    .await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{planned_id}/update"),
        &pm_bearer,
        Some(update_body(&future_date)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn interpreter_reports_need_a_confirmed_appointment_and_say_so() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interp-report-status-gate");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Planned interpreting {tag}"),
        "planned",
        &berlin_today().to_string(),
    )
    .await;
    sqlx::query(
        "UPDATE appointments
         SET interpreter_id = $2, interpreter_response = 'accepted'
         WHERE id = $1",
    )
    .bind(appointment_id)
    .bind(interpreter_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &auth_header_for(interpreter_id, "interpreter"),
        Some(json!({ "hours": 1.5, "report_text": "planned only" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "appointment_report_status_not_open");
    assert_eq!(body["appointment_status"], "planned");

    sqlx::query(
        r#"INSERT INTO interpreter_reports (appointment_id, interpreter_id, hours, report_text)
           VALUES ($1, $2, 1.5, 'submitted while confirmed')"#,
    )
    .bind(appointment_id)
    .bind(interpreter_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report/approve"),
        &auth_header_for(pm_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "appointment_report_status_not_open");
}

#[tokio::test]
async fn interpreter_reports_open_on_the_appointment_date() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interp-report-date-gate");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let order_id = seed_order(
        &pool,
        patient_id,
        pm_id,
        &format!("ORD-RPT-{tag}"),
        "execution",
        "active",
        "Interpreter support",
    )
    .await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    let interpreter_service_id = seed_agency_service_catalog_item(
        &pool,
        admin_id,
        "interpreter_hours",
        "Interpreter hours",
        "2026-01-01",
    )
    .await;
    // Approval bills the hours by consuming this planned line.
    let planned_line = seed_planned_order_service(
        &pool,
        order_id,
        patient_id,
        Some(interpreter_service_id),
        "Dolmetscher-/Betreuungsleistung",
        "4",
        1,
    )
    .await;
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let book = |title: String, date: String| {
        let pool = pool.clone();
        async move {
            let appointment_id = seed_appointment(
                &pool,
                patient_id,
                provider_id,
                doctor_id,
                pm_id,
                &title,
                "confirmed",
                &date,
            )
            .await;
            sqlx::query(
                "UPDATE appointments
                 SET order_id = $2, interpreter_id = $3, interpreter_response = 'accepted'
                 WHERE id = $1",
            )
            .bind(appointment_id)
            .bind(order_id)
            .bind(interpreter_id)
            .execute(&pool)
            .await
            .unwrap();
            appointment_id
        }
    };

    let today = berlin_today();
    let future_date = (today + chrono::Duration::days(10)).to_string();
    let future_id = book(format!("Future interpreting {tag}"), future_date.clone()).await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{future_id}/report"),
        &interpreter_bearer,
        Some(json!({ "hours": 2.5, "report_text": "too early" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "appointment_report_before_date");
    assert_eq!(body["appointment_id"], future_id.to_string());
    assert_eq!(body["appointment_date"], future_date);
    let report_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM interpreter_reports WHERE appointment_id = $1")
            .bind(future_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(report_count, 0);

    // A pending report that predates the rule cannot be approved either ...
    let early_report: Uuid = sqlx::query_scalar(
        r#"INSERT INTO interpreter_reports (appointment_id, interpreter_id, hours, report_text)
           VALUES ($1, $2, 2.5, 'submitted before the date rule')
           RETURNING id"#,
    )
    .bind(future_id)
    .bind(interpreter_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{future_id}/report/approve"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "appointment_report_before_date");
    let early_status: String =
        sqlx::query_scalar("SELECT approval_status FROM interpreter_reports WHERE id = $1")
            .bind(early_report)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(early_status, "pending");
    let billed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM order_leistungen WHERE source_interpreter_report_id = $1",
    )
    .bind(early_report)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(billed, 0);
    assert_eq!(
        order_service_state(&pool, planned_line).await,
        ("planned".to_string(), "4".to_string(), None)
    );

    // ... but it can still be rejected.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{future_id}/report/reject"),
        &pm_bearer,
        Some(json!({ "notes": "Submit after the appointment" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Same day: submit and approval go through and bill the hours.
    let today_id = book(format!("Same-day interpreting {tag}"), today.to_string()).await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{today_id}/report"),
        &interpreter_bearer,
        Some(json!({ "hours": 2.5, "report_text": "same day" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let today_report = body["id"].as_str().unwrap().to_string();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{today_id}/report/approve"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (line_status, quantity, source_report) = order_service_state(&pool, planned_line).await;
    assert_eq!(line_status, "approved");
    assert_eq!(quantity.parse::<f64>().unwrap(), 2.5);
    assert_eq!(source_report.map(|id| id.to_string()), Some(today_report));
}

#[tokio::test]
async fn recurring_completion_scope_is_rejected_while_it_contains_future_occurrences() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("recurring-complete-date-gate");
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
            "title": format!("Recurring therapy {tag}"),
            "date": berlin_today().to_string(),
            "time_start": "07:00",
            "time_end": "07:30",
            "recurrence_frequency": "weekly",
            "recurrence_interval": 1,
            "recurrence_count": 3
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let root_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let occurrence_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT id
           FROM appointments
           WHERE recurrence_series_id = $1
           ORDER BY recurrence_index"#,
    )
    .bind(root_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(occurrence_ids.len(), 3);

    for (target, scope) in [(root_id, "series"), (occurrence_ids[1], "following")] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/appointments/{target}/status"),
            &pm_bearer,
            Some(json!({ "status": "completed", "recurrence_scope": scope })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{scope}: {body}");
        assert_eq!(body["code"], "appointment_completion_before_date");
    }
    for id in &occurrence_ids {
        assert_eq!(appointment_status(&pool, *id).await, "planned");
    }

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{root_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "confirmed", "recurrence_scope": "series" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["affected_count"], 3);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{root_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "completed", "recurrence_scope": "single" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(appointment_status(&pool, root_id).await, "completed");
    assert_eq!(
        appointment_status(&pool, occurrence_ids[1]).await,
        "confirmed"
    );
}

/// Appointment tasks follow the work-center rules (no exemption): the
/// assignee takes the task to review, the creator closes it, every change
/// needs the current `updated_at`, is written to the task history and
/// notifies the creator. The legacy `/tasks/{id}/status` path runs the same
/// handler as `/concierge-operational-items/{id}/status`.
#[tokio::test]
async fn tasks_can_be_created_for_appointment_and_completed_through_review() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("task-flow");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Appointment {tag}"),
        "confirmed",
        "2026-04-26",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/tasks",
        &pm_bearer,
        Some(json!({
            "title": "Prepare briefing",
            "description": "Call clinic before arrival",
            "assigned_to": interpreter_id,
            "appointment_id": appointment_id,
            "priority": "high",
            "due_date": "2026-04-25T09:00:00+00:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let task_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/tasks?appointment_id={appointment_id}"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["assigned_to"], interpreter_id.to_string());
    assert_eq!(items[0]["assigned_by_role"], "patient_manager");
    assert_eq!(items[0]["priority"], "high");
    let created_at_version = items[0]["updated_at"].clone();

    // Without the optimistic-lock token the status cannot change.
    let status_path = format!("/api/v1/tasks/{task_id}/status");
    let (status, body) = json_request(
        &app,
        "POST",
        &status_path,
        &interpreter_bearer,
        Some(json!({ "status": "in_progress" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // The assignee cannot skip the review step.
    let (status, body) = json_request(
        &app,
        "POST",
        &status_path,
        &interpreter_bearer,
        Some(json!({ "expected_updated_at": created_at_version, "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["message"], "Invalid task status transition");

    let (status, started) = json_request(
        &app,
        "POST",
        &status_path,
        &interpreter_bearer,
        Some(json!({ "expected_updated_at": created_at_version, "status": "in_progress" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    assert_eq!(started["status"], "in_progress");

    // A stale token is a concurrent change.
    let (status, body) = json_request(
        &app,
        "POST",
        &status_path,
        &interpreter_bearer,
        Some(json!({ "expected_updated_at": created_at_version, "status": "review" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    let (status, in_review) = json_request(
        &app,
        "POST",
        &status_path,
        &interpreter_bearer,
        Some(json!({ "expected_updated_at": started["updated_at"], "status": "review" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{in_review}");
    assert_eq!(in_review["status"], "review");

    // The creator reviews and closes the task through the work-center path.
    let (status, completed) = json_request(
        &app,
        "POST",
        &format!("/api/v1/concierge-operational-items/{task_id}/status"),
        &pm_bearer,
        Some(json!({ "expected_updated_at": in_review["updated_at"], "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{completed}");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/tasks/{task_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "completed");

    let task_uuid = Uuid::parse_str(&task_id).unwrap();
    let history: Vec<String> = sqlx::query_scalar(
        r#"SELECT payload->>'status'
           FROM concierge_operational_task_events
           WHERE task_id = $1 AND event_type = 'status_changed'
           ORDER BY created_at, id"#,
    )
    .bind(task_uuid)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(history, vec!["in_progress", "review", "completed"]);
    let creator_notifications: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM user_notifications
           WHERE user_id = $1 AND entity_id = $2 AND kind = 'operational_task_updated'"#,
    )
    .bind(pm_id)
    .bind(task_uuid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(creator_notifications, 2, "one per assignee status change");

    // An archived task cannot change its status any more. An archive always
    // records who archived the task.
    sqlx::query("UPDATE tasks SET archived_at = now(), archived_by = $2 WHERE id = $1")
        .bind(task_uuid)
        .bind(pm_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &status_path,
        &pm_bearer,
        Some(json!({ "expected_updated_at": completed["updated_at"], "status": "in_progress" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

#[tokio::test]
async fn tasks_require_patient_link_for_operational_assignee() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("task-scope");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        &format!("Appointment {tag}"),
        "confirmed",
        "2026-04-27",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/tasks",
        &pm_bearer,
        Some(json!({
            "title": "Unlinked task",
            "assigned_to": interpreter_id,
            "appointment_id": appointment_id,
            "priority": "normal"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["message"],
        "Assignee must be linked to patient before task assignment"
    );
}

#[tokio::test]
async fn completed_non_medical_appointment_creates_billing_handoff_task() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("billing-handoff");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Italy").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = if let Some(existing) = sqlx::query_scalar(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role = 'billing'
           ORDER BY created_at
           LIMIT 1"#,
    )
    .fetch_optional(&pool)
    .await
    .unwrap()
    {
        existing
    } else {
        seed_user(&pool, &tag, "billing").await
    };

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let appointment_id = seed_appointment_with_type(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        pm_id,
        "VIP chauffeur",
        "confirmed",
        "2026-05-03",
        "non_medical",
        Some("Munich"),
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    sqlx::query(
        r#"UPDATE appointment_checklists
           SET is_completed = true,
               completed_by = $2,
               completed_at = now()
           WHERE appointment_id = $1"#,
    )
    .bind(appointment_id)
    .bind(pm_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let billing_bearer = auth_header_for(billing_id, "billing");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/tasks?appointment_id={appointment_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.iter().any(|item| {
        item["title"]
            .as_str()
            .unwrap_or_default()
            .contains("Billing handoff")
    }));
}

#[tokio::test]
async fn appointments_list_supports_owner_filter() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-owner-filter");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let owner_a = seed_user(&pool, &format!("{tag}-a"), "patient_manager").await;
    let owner_b = seed_user(&pool, &format!("{tag}-b"), "concierge").await;

    let apt_a = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Owned by PM",
        "confirmed",
        "2026-05-05",
    )
    .await;
    let apt_b = seed_appointment_with_type(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Owned by concierge",
        "planned",
        "2026-05-06",
        "non_medical",
        Some("Hotel"),
    )
    .await;

    sqlx::query("UPDATE appointments SET owner_user_id = $2 WHERE id = $1")
        .bind(apt_a)
        .bind(owner_a)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE appointments SET owner_user_id = $2 WHERE id = $1")
        .bind(apt_b)
        .bind(owner_b)
        .execute(&pool)
        .await
        .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments?owner_user_id={owner_b}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], apt_b.to_string());
    assert_eq!(items[0]["owner_user_id"], owner_b.to_string());
}

#[tokio::test]
async fn teamlead_books_an_interpreter_but_keeps_the_ownership() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("teamlead-owner-create");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let teamlead_id = seed_user(&pool, &tag, "teamlead_interpreter").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;

    seed_patient_assignment(&pool, patient_id, teamlead_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let teamlead_bearer = auth_header_for(teamlead_id, "teamlead_interpreter");
    let create = |owner_user_id: Option<Uuid>| {
        let app = app.clone();
        let bearer = teamlead_bearer.clone();
        async move {
            json_request(
                &app,
                "POST",
                "/api/v1/appointments",
                &bearer,
                Some(json!({
                    "patient_id": patient_id,
                    "provider_id": provider_id,
                    "doctor_id": doctor_id,
                    "owner_user_id": owner_user_id,
                    "interpreter_id": interpreter_id,
                    "appointment_type": "medical",
                    "title": "Interpreter-covered consultation",
                    "date": "2026-05-07",
                    "time_start": "13:00",
                    "time_end": "14:00"
                })),
            )
            .await
        }
    };

    // An interpreter cannot work on (edit) an appointment, so it cannot own one.
    let (status, body) = create(Some(interpreter_id)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let (status, body) = create(None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let appointment_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &teamlead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["owner_user_id"], teamlead_id.to_string());
    assert_eq!(body["interpreter_id"], interpreter_id.to_string());
}

#[tokio::test]
async fn concierge_can_only_create_non_medical_appointments_for_self_owned_flow() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("concierge-owner-create");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Austria").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;

    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;

    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let (status, _) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &concierge_bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": concierge_id,
            "appointment_type": "medical",
            "title": "Forbidden medical slot",
            "date": "2026-05-08"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &concierge_bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": concierge_id,
            "appointment_type": "non_medical",
            "title": "Airport VIP handoff",
            "date": "2026-05-08"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["conflicts"]["has_conflicts"], false);
}

#[tokio::test]
async fn patient_manager_can_reschedule_appointment_and_reassign_owner() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-update-pm");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_a = seed_provider(&pool, &format!("{tag}-a")).await;
    let doctor_a = seed_doctor(&pool, provider_a, &format!("{tag}-a")).await;
    let provider_b = seed_provider(&pool, &format!("{tag}-b")).await;
    let doctor_b = seed_doctor(&pool, provider_b, &format!("{tag}-b")).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let owner_b = seed_user(&pool, &format!("{tag}-owner"), "concierge").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let appointment_id = seed_appointment_slot(
        &pool,
        patient_id,
        provider_a,
        doctor_a,
        admin_id,
        "Initial consultation",
        "planned",
        "2026-05-12",
        "medical",
        Some("09:00"),
        Some("10:00"),
        None,
    )
    .await;

    seed_appointment_slot(
        &pool,
        patient_id,
        provider_b,
        doctor_b,
        admin_id,
        "Existing later slot",
        "confirmed",
        "2026-05-14",
        "medical",
        Some("15:00"),
        Some("16:00"),
        None,
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_b,
            "doctor_id": doctor_b,
            "owner_user_id": owner_b,
            "interpreter_id": null,
            "title": "Rescheduled specialist consultation",
            "date": "2026-05-14",
            "time_start": "13:15",
            "time_end": "13:45",
            "location": "Vienna"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);
    assert_eq!(body["conflicts"]["has_conflicts"], false);
    assert_eq!(body["conflicts"]["patient_conflict_count"], 0);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["provider_id"], provider_b.to_string());
    assert_eq!(body["doctor_id"], doctor_b.to_string());
    assert_eq!(body["owner_user_id"], owner_b.to_string());
    assert_eq!(body["title"], "Rescheduled specialist consultation");
    assert_eq!(body["date"], "2026-05-14");
    assert_eq!(body["time_start"], "13:15");
    assert_eq!(body["time_end"], "13:45");
    assert_eq!(body["location"], "Vienna");
}

#[tokio::test]
async fn teamlead_cannot_reassign_owner_to_patient_manager_during_reschedule() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-update-teamlead");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let teamlead_id = seed_user(&pool, &tag, "teamlead_interpreter").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;

    seed_patient_assignment(&pool, patient_id, teamlead_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let appointment_id = seed_appointment_slot(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Teamlead-owned consultation",
        "planned",
        "2026-05-15",
        "medical",
        Some("10:00"),
        Some("11:00"),
        Some(interpreter_id),
    )
    .await;

    sqlx::query("UPDATE appointments SET owner_user_id = $2 WHERE id = $1")
        .bind(appointment_id)
        .bind(teamlead_id)
        .execute(&pool)
        .await
        .unwrap();

    let teamlead_bearer = auth_header_for(teamlead_id, "teamlead_interpreter");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/update"),
        &teamlead_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": interpreter_id,
            "title": "Forbidden owner reassignment",
            "date": "2026-05-15",
            "time_start": "10:30",
            "time_end": "11:30",
            "location": "Remote"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let reassign = |owner_user_id: Uuid| {
        let app = app.clone();
        let bearer = teamlead_bearer.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/appointments/{appointment_id}/update"),
                &bearer,
                Some(json!({
                    "provider_id": provider_id,
                    "doctor_id": doctor_id,
                    "owner_user_id": owner_user_id,
                    "interpreter_id": interpreter_id,
                    "title": "Team lead follow-up",
                    "date": "2026-05-15",
                    "time_start": "10:30",
                    "time_end": "11:30",
                    "location": "Remote"
                })),
            )
            .await
        }
    };

    // An interpreter cannot work on (edit) an appointment, so it cannot own one.
    let (status, body) = reassign(interpreter_id).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let other_teamlead_id = seed_user(&pool, &format!("{tag}-tl2"), "teamlead_interpreter").await;
    let (status, body) = reassign(other_teamlead_id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &auth_header_for(admin_id, "ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["owner_user_id"], other_teamlead_id.to_string());
}

#[tokio::test]
async fn reschedule_with_same_interpreter_resets_response() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-update-interpreter");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-int"), "interpreter").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let appointment_id = seed_appointment_slot(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Interpreter scheduled consultation",
        "confirmed",
        "2026-05-16",
        "medical",
        Some("11:00"),
        Some("12:00"),
        Some(interpreter_id),
    )
    .await;

    sqlx::query(
        "UPDATE appointments SET interpreter_response = 'accepted', owner_user_id = $2 WHERE id = $1",
    )
    .bind(appointment_id)
    .bind(pm_id)
    .execute(&pool)
    .await
    .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/update"),
        &pm_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": pm_id,
            "interpreter_id": interpreter_id,
            "title": "Interpreter scheduled consultation",
            "date": "2026-05-16",
            "time_start": "12:00",
            "time_end": "13:00",
            "location": "Clinic room 2"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["interpreter_response"], "pending");
    assert_eq!(body["time_start"], "12:00");
    assert_eq!(body["time_end"], "13:00");
}

#[tokio::test]
async fn concierge_can_reschedule_non_medical_but_not_medical_appointments() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-update-concierge");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Austria").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;

    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;

    let non_medical_id = seed_appointment_with_type(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Airport pickup",
        "planned",
        "2026-05-17",
        "non_medical",
        Some("Airport"),
    )
    .await;
    let medical_id = seed_appointment_with_type(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Clinical check",
        "planned",
        "2026-05-18",
        "medical",
        Some("Clinic"),
    )
    .await;

    sqlx::query("UPDATE appointments SET owner_user_id = $2 WHERE id = $1")
        .bind(non_medical_id)
        .bind(concierge_id)
        .execute(&pool)
        .await
        .unwrap();

    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{non_medical_id}/update"),
        &concierge_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": concierge_id,
            "interpreter_id": null,
            "title": "Airport pickup rescheduled",
            "date": "2026-05-17",
            "time_start": "18:00",
            "time_end": "19:00",
            "location": "VIP terminal"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{medical_id}/update"),
        &concierge_bearer,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "owner_user_id": concierge_id,
            "interpreter_id": null,
            "title": "Forbidden medical reschedule",
            "date": "2026-05-18",
            "time_start": "09:00",
            "time_end": "10:00",
            "location": "Clinic"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn concierge_service_update_and_completion_flow_sets_ready_for_billing() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("concierge-service-flow");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "France").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "appointment_type": "non_medical",
            "title": "VIP chauffeur",
            "date": "2026-05-04",
            "time_start": "12:00",
            "time_end": "14:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let appointment_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/concierge-services?appointment_id={appointment_id}"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let service_id = body[0]["id"].as_str().unwrap().to_string();

    let (status, booking) = json_request(
        &app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/book-provider"),
        &concierge_bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "provider_id": provider_id,
            "booking_state": "requested",
            "channel": "phone",
            "booking_reference": "VIP-REF-42",
            "starts_at": "2026-05-04T12:00:00Z",
            "ends_at": "2026-05-04T14:00:00Z",
            "service_address": "Airport arrivals"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{booking}");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/update"),
        &concierge_bearer,
        Some(json!({
            "booking_reference": "VIP-REF-42",
            "vendor_name": "Elite Drives",
            "actual_cost": 189.50,
            "service_notes": "Pickup confirmed with chauffeur"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "booked");
    assert_eq!(body["booking_reference"], "VIP-REF-42");
    assert_eq!(body["vendor_name"], "Elite Drives");
    assert_eq!(body["actual_cost"], "189.50");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/update"),
        &concierge_bearer,
        Some(json!({
            "booking_reference": null,
            "vendor_name": null,
            "starts_at": null,
            "ends_at": null,
            "actual_cost": null,
            "service_notes": null
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["booking_reference"].is_null());
    assert!(body["vendor_name"].is_null());
    assert!(body["starts_at"].is_null());
    assert!(body["ends_at"].is_null());
    assert!(body["actual_cost"].is_null());
    assert!(body["service_notes"].is_null());

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/update"),
        &concierge_bearer,
        Some(json!({
            "title": "Concierge should not rename operational service"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["message"],
        "Concierge can only update operational service fields"
    );

    // Owner decision 2026-11-12: the concierge may set the internal cost
    // estimate of an existing service, and nothing of the protected fields.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/update"),
        &concierge_bearer,
        Some(json!({ "cost_estimate": 450.50 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["cost_estimate"], "450.50");
    for refused in [
        json!({ "cost_estimate": 10.0, "title": "Renamed" }),
        json!({ "cost_estimate": 10.0, "quantity": 2 }),
        json!({ "provider_id": provider_id }),
        json!({ "unit_price": 10.0 }),
        json!({ "currency": "CHF" }),
        json!({ "billing_status": "ready" }),
        json!({ "billing_notes": "Concierge billing note" }),
    ] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/concierge-services/{service_id}/update"),
            &concierge_bearer,
            Some(refused.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{refused}: {body}");
        assert_eq!(
            body["message"],
            "Concierge can only update operational service fields"
        );
    }
    let stored_estimate: Option<rust_decimal::Decimal> =
        sqlx::query_scalar("SELECT cost_estimate FROM concierge_services WHERE id = $1")
            .bind(Uuid::parse_str(&service_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        stored_estimate.map(|value| value.to_string()).as_deref(),
        Some("450.50")
    );
    let audit_service_id = Uuid::parse_str(&service_id).unwrap();
    support::wait_until("concierge cost estimate audit", || async {
        sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM audit_log
                   WHERE action = 'update_concierge_service'
                     AND entity_id = $1
                     AND user_id = $2
                     AND context->>'cost_estimate_changed' = 'true')"#,
        )
        .bind(audit_service_id)
        .bind(concierge_id)
        .fetch_one(&pool)
        .await
        .unwrap()
    })
    .await;

    sqlx::query(
        r#"UPDATE appointment_checklists
           SET is_completed = true,
               completed_by = $2,
               completed_at = now()
           WHERE appointment_id = $1"#,
    )
    .bind(appointment_id)
    .bind(pm_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/concierge-services/{service_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "completed");
    assert_eq!(body["billing_status"], "ready");

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/concierge-services?billing_status=ready&service_kind=chauffeur",
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.iter().any(|item| item["id"] == service_id));
}

#[tokio::test]
async fn assigned_concierge_can_delete_draft_service_with_optimistic_lock() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("concierge-service-delete");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Germany").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "appointment_type": "non_medical",
            "title": "Request to delete",
            "date": "2026-05-05",
            "time_start": "12:00",
            "time_end": "13:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let appointment_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/concierge-services?appointment_id={appointment_id}"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let service_id = body[0]["id"].as_str().unwrap();
    let expected_updated_at = body[0]["updated_at"].as_str().unwrap();

    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/concierge-services/{service_id}"),
        &concierge_bearer,
        Some(json!({ "expected_updated_at": expected_updated_at })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(body.is_null());

    let remaining: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM concierge_services WHERE id = $1")
            .bind(Uuid::parse_str(service_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(remaining, 0);
}

#[tokio::test]
async fn concierge_service_billing_follows_delivery_and_history_blocks_delete() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("concierge-service-billing");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Germany").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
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
            "appointment_type": "non_medical",
            "title": format!("Transfer {tag}"),
            "date": berlin_today().to_string(),
            "time_start": "08:00",
            "time_end": "09:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let appointment_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
    let service_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM concierge_services WHERE appointment_id = $1 AND request_source = 'appointment_bootstrap'",
    )
    .bind(appointment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let cancelled_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO concierge_services (
               patient_id, appointment_id, service_kind, title, status, billing_status, created_by
           ) VALUES ($1, $2, 'transfer', $3, 'cancelled', 'draft', $4)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(appointment_id)
    .bind(format!("Cancelled key handover {tag}"))
    .bind(pm_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // The form resends the unchanged draft billing status; completing the
    // service still hands it to billing.
    let update_path = format!("/api/v1/concierge-services/{service_id}/update");
    for next in ["in_service", "completed"] {
        let (status, body) = json_request(
            &app,
            "POST",
            &update_path,
            &pm_bearer,
            Some(json!({ "status": next, "billing_status": "draft" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{next}: {body}");
    }
    let billing: String =
        sqlx::query_scalar("SELECT billing_status FROM concierge_services WHERE id = $1")
            .bind(service_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(billing, "ready");

    // Completing the appointment does not bill the cancelled service.
    sqlx::query("UPDATE appointment_checklists SET is_completed = true WHERE appointment_id = $1")
        .bind(appointment_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let cancelled: (String, String, bool) = sqlx::query_as(
        "SELECT status, billing_status, completed_at IS NULL FROM concierge_services WHERE id = $1",
    )
    .bind(cancelled_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        cancelled,
        ("cancelled".to_string(), "draft".to_string(), true)
    );

    // Key custody history keeps the service from being deleted.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/concierge-services/{cancelled_id}/key-events"),
        &pm_bearer,
        Some(json!({ "action": "received", "responsible_user_id": pm_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let updated_at: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT updated_at FROM concierge_services WHERE id = $1")
            .bind(cancelled_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/concierge-services/{cancelled_id}"),
        &pm_bearer,
        Some(json!({ "expected_updated_at": updated_at.to_rfc3339() })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

#[tokio::test]
async fn billing_can_only_update_financial_fields_on_concierge_service() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("billing-concierge-boundary");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Italy").await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "appointment_type": "non_medical",
            "title": "Airport transfer",
            "date": "2026-05-12",
            "time_start": "08:00",
            "time_end": "09:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let appointment_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/concierge-services?appointment_id={appointment_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let service_id = body[0]["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/update"),
        &billing_bearer,
        Some(json!({
            "actual_cost": 129.50,
            "billing_status": "ready",
            "billing_notes": "Ready for invoice handoff"
        })),
    )
    .await;
    // Billing readiness follows the service task (owner decision 2026-09-28):
    // a planned service is not ready for billing.
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/update"),
        &billing_bearer,
        Some(json!({
            "actual_cost": 129.50,
            "billing_notes": "Ready for invoice handoff"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["actual_cost"], "129.50");
    assert_eq!(body["billing_status"], "draft");
    assert_eq!(body["billing_notes"], "Ready for invoice handoff");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/concierge-services/{service_id}/update"),
        &billing_bearer,
        Some(json!({
            "title": "Billing should not rename operational service"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        body["message"],
        "Billing can only update cost handoff and billing fields"
    );
}

#[tokio::test]
async fn appointment_conflicts_endpoint_reports_patient_and_interpreter_overlaps() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-conflicts");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let other_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-other")).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let other_provider_id = seed_provider(&pool, &format!("{tag}-other")).await;
    let other_doctor_id = seed_doctor(&pool, other_provider_id, &format!("{tag}-other")).await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    seed_appointment_slot(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Patient overlap",
        "confirmed",
        "2026-04-28",
        "medical",
        Some("10:00"),
        Some("11:00"),
        None,
    )
    .await;

    seed_appointment_slot(
        &pool,
        other_patient_id,
        other_provider_id,
        other_doctor_id,
        admin_id,
        "Interpreter overlap",
        "planned",
        "2026-04-28",
        "medical",
        Some("10:30"),
        Some("11:30"),
        Some(interpreter_id),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!(
            "/api/v1/appointments/meta/conflicts?patient_id={patient_id}&interpreter_id={interpreter_id}&doctor_id={doctor_id}&date=2026-04-28&time_start=10:15&time_end=10:45"
        ),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["has_conflicts"], true);
    assert_eq!(body["patient_conflict_count"], 1);
    assert_eq!(body["interpreter_conflict_count"], 1);
    assert_eq!(body["doctor_conflict_count"], 1);
    assert_eq!(body["patient_conflicts"][0]["title"], "Patient overlap");
    assert_eq!(body["doctor_conflicts"][0]["title"], "Patient overlap");
}

#[tokio::test]
async fn create_appointment_returns_conflict_error_for_overlapping_slot() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("apt-create-conflict");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;

    seed_appointment_slot(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Existing overlap",
        "confirmed",
        "2026-04-29",
        "medical",
        Some("09:00"),
        Some("10:00"),
        Some(interpreter_id),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/appointments",
        &bearer,
        Some(json!({
            "patient_id": patient_id,
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "interpreter_id": interpreter_id,
            "appointment_type": "medical",
            "title": "New conflicting appointment",
            "date": "2026-04-29",
            "time_start": "09:30",
            "time_end": "10:15"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let message = body["message"].as_str().unwrap_or_default();
    assert!(message.contains("Appointment conflict"));
    assert!(message.contains("patient/interpreter/doctor"));
    assert!(message.contains("Existing overlap"));
    assert!(message.contains("09:00-10:00"));
    assert_eq!(body["conflicts"]["has_conflicts"], true);
    assert_eq!(body["conflicts"]["patient_conflict_count"], 1);
    assert_eq!(body["conflicts"]["interpreter_conflict_count"], 1);
    assert_eq!(body["conflicts"]["doctor_conflict_count"], 1);
    assert_eq!(
        body["conflicts"]["patient_conflicts"][0]["title"],
        "Existing overlap"
    );
    assert_eq!(
        body["conflicts"]["patient_conflicts"][0]["time_start"],
        "09:00"
    );
}

#[tokio::test]
async fn providers_list_supports_country_and_doctor_filters() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-filters");
    let sales_id = seed_user(&pool, &format!("{tag}-sales"), "sales").await;
    let non_medical_provider_id =
        seed_provider_with_type(&pool, &format!("{tag}-travel"), "non_medical", "Poland").await;
    let medical_provider_id =
        seed_provider_with_type(&pool, &format!("{tag}-clinic"), "medical", "Germany").await;

    sqlx::query("UPDATE providers SET fachbereich = $2 WHERE id = $1")
        .bind(non_medical_provider_id)
        .bind("Travel assistance")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE providers SET fachbereich = $2 WHERE id = $1")
        .bind(medical_provider_id)
        .bind("Cardiology")
        .execute(&pool)
        .await
        .unwrap();

    let _ = seed_doctor(&pool, non_medical_provider_id, &format!("{tag}-guide")).await;
    let _ = seed_service(
        &pool,
        non_medical_provider_id,
        "VIP transfer",
        "Airport and hotel concierge support",
    )
    .await;
    sqlx::query(
        r#"UPDATE provider_doctors
           SET name = $2, fachbereich = $3
           WHERE provider_id = $1"#,
    )
    .bind(non_medical_provider_id)
    .bind("Guide Anna")
    .bind("Travel")
    .execute(&pool)
    .await
    .unwrap();

    let _ = seed_doctor(&pool, medical_provider_id, &format!("{tag}-cardio")).await;
    sqlx::query(
        r#"UPDATE provider_doctors
           SET name = $2, fachbereich = $3
           WHERE provider_id = $1"#,
    )
    .bind(medical_provider_id)
    .bind("Dr Cardio")
    .bind("Cardiology")
    .execute(&pool)
    .await
    .unwrap();

    let sales_bearer = auth_header_for(sales_id, "sales");
    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/providers?provider_type=non_medical&country=Poland&doctor_name=Guide&doctor_fachbereich=Travel&service_name=transfer",
        &sales_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], non_medical_provider_id.to_string());
    assert_eq!(items[0]["provider_type"], "non_medical");
}

#[tokio::test]
async fn providers_list_supports_all_and_inactive_only_filters() {
    let Some((app, pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-active-filter");
    let active_provider_id =
        seed_provider_with_type(&pool, &format!("{tag}-active"), "medical", "Germany").await;
    let inactive_provider_id =
        seed_provider_with_type(&pool, &format!("{tag}-inactive"), "medical", "Germany").await;
    let taxonomy_node_id =
        assign_primary_provider_taxonomy(&pool, inactive_provider_id, "medical_pharmacies").await;
    sqlx::query("UPDATE providers SET is_active = false WHERE id = $1")
        .bind(inactive_provider_id)
        .execute(&pool)
        .await
        .unwrap();

    let provider_ids = |body: &Value| -> Vec<String> {
        body.as_array()
            .expect("providers array")
            .iter()
            .filter_map(|item| item["id"].as_str().map(ToOwned::to_owned))
            .collect()
    };

    let (status, default_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers?search={tag}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids = provider_ids(&default_body);
    assert!(ids.contains(&active_provider_id.to_string()));
    assert!(!ids.contains(&inactive_provider_id.to_string()));

    let (status, all_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers?search={tag}&active_only=false"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids = provider_ids(&all_body);
    assert!(ids.contains(&active_provider_id.to_string()));
    assert!(ids.contains(&inactive_provider_id.to_string()));

    let (status, inactive_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers?search={tag}&is_active=false"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids = provider_ids(&inactive_body);
    assert!(!ids.contains(&active_provider_id.to_string()));
    assert!(ids.contains(&inactive_provider_id.to_string()));

    let (status, inactive_taxonomy_body) = json_request(
        &app,
        "GET",
        &format!(
            "/api/v1/providers?search={tag}&is_active=false&taxonomy_node_id={taxonomy_node_id}"
        ),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids = provider_ids(&inactive_taxonomy_body);
    assert_eq!(ids, vec![inactive_provider_id.to_string()]);
}

#[tokio::test]
async fn providers_list_and_detail_include_non_medical_concierge_activity() {
    let Some((app, pool, admin_id, ceo_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-concierge-activity");
    let sales_id = seed_user(&pool, &tag, "sales").await;
    let sales_bearer = auth_header_for(sales_id, "sales");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Austria").await;

    let concierge_service_id = seed_provider_concierge_service(
        &pool,
        ProviderConciergeServiceSeed {
            patient_id,
            provider_id,
            created_by: admin_id,
            service_kind: "vip_terminal",
            title: "VIP terminal escort",
            vendor_name: "Elite Drives",
            status: "planned",
        },
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/providers?provider_type=non_medical&service_name=Elite&search=escort",
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], provider_id.to_string());
    assert_eq!(items[0]["concierge_service_count"], 1);
    assert_eq!(items[0]["open_concierge_service_count"], 1);
    assert_eq!(items[0]["service_count"], 0);
    assert_ne!(items[0]["last_interaction_at"], Value::Null);

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["linked_patients"][0]["concierge_count"], 1);
    assert!(
        detail["interactions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| {
                item["id"] == concierge_service_id.to_string()
                    && item["kind"] == "concierge_service"
                    && item["appointment_type"] == "vip_terminal"
                    && item["location"] == "Elite Drives"
            })
    );

    // Sales holds no `patients.view`: the registry stays readable, but nothing
    // about the patients behind it (linked patients, interactions, the last
    // contact) is returned.
    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/providers?provider_type=non_medical&service_name=Elite&search=escort",
        &sales_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body[0]["id"], provider_id.to_string());
    assert_eq!(body[0]["last_interaction_at"], Value::Null);
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}"),
        &sales_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["linked_patients"], json!([]));
    assert_eq!(detail["interactions"], json!([]));
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}/patients"),
        &sales_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn sales_can_read_provider_registry_but_cannot_update_provider() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("sales-provider-readonly");
    let sales_id = seed_user(&pool, &tag, "sales").await;
    let sales_bearer = auth_header_for(sales_id, "sales");
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Italy").await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}"),
        &sales_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], provider_id.to_string());
    assert_eq!(body["provider_type"], "non_medical");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/update"),
        &sales_bearer,
        Some(json!({
            "name": "Sales must stay read only",
            "provider_type": "non_medical"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn concierge_can_update_all_non_medical_providers_but_not_medical_providers() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("concierge-provider-update");
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let first_non_medical_id =
        seed_provider_with_type(&pool, &format!("{tag}-travel"), "non_medical", "Italy").await;
    let second_non_medical_id =
        seed_provider_with_type(&pool, &format!("{tag}-hotel"), "non_medical", "Austria").await;
    let medical_id =
        seed_provider_with_type(&pool, &format!("{tag}-clinic"), "medical", "Germany").await;

    for (provider_id, name) in [
        (first_non_medical_id, format!("Travel updated {tag}")),
        (second_non_medical_id, format!("Hotel updated {tag}")),
    ] {
        let (status, _) = json_request(
            &app,
            "POST",
            &format!("/api/v1/providers/{provider_id}/update"),
            &concierge_bearer,
            Some(json!({
                "name": name,
                "provider_type": "non_medical"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let stored_name: String = sqlx::query_scalar("SELECT name FROM providers WHERE id = $1")
            .bind(provider_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stored_name, name);
    }

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{medical_id}/update"),
        &concierge_bearer,
        Some(json!({
            "name": format!("Clinic forbidden {tag}"),
            "provider_type": "non_medical"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{first_non_medical_id}/update"),
        &concierge_bearer,
        Some(json!({
            "name": format!("Travel converted {tag}"),
            "provider_type": "medical"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let stored_types: Vec<String> = sqlx::query_scalar(
        "SELECT provider_type FROM providers WHERE id = ANY($1) ORDER BY provider_type",
    )
    .bind(vec![first_non_medical_id, medical_id])
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(stored_types, vec!["medical", "non_medical"]);
}

#[tokio::test]
async fn provider_and_doctor_detail_expose_linked_patients_and_interactions() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-detail");
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    sqlx::query(
        r#"UPDATE providers
           SET legal_name = $2,
               tax_id = $3
           WHERE id = $1"#,
    )
    .bind(provider_id)
    .bind(format!("Clinic Legal {tag} GmbH"))
    .bind(format!("DE-TAX-{tag}"))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE provider_doctors
           SET languages = $3,
               license_number = $4,
               licensing_country = $5,
               licensing_valid_until = $6
           WHERE provider_id = $1
             AND id = $2"#,
    )
    .bind(provider_id)
    .bind(doctor_id)
    .bind(vec!["de".to_string(), "en".to_string()])
    .bind(format!("LIC-{tag}"))
    .bind("DE")
    .bind(chrono::NaiveDate::from_ymd_opt(2027, 12, 31).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Visit {tag}"),
        "confirmed",
        "2026-04-20",
    )
    .await;
    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("O-{tag}"),
        "execution",
        "active",
        "Provider interaction chain",
    )
    .await;
    seed_leistung(
        &pool,
        order_id,
        provider_id,
        doctor_id,
        &format!("Leistung {tag}"),
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let linked_patients = body["linked_patients"].as_array().unwrap();
    assert_eq!(linked_patients.len(), 1);
    assert_eq!(linked_patients[0]["id"], patient_id.to_string());
    assert_eq!(linked_patients[0]["appointment_count"], 1);
    assert_eq!(linked_patients[0]["leistung_count"], 1);
    assert_eq!(body["legal_name"], format!("Clinic Legal {tag} GmbH"));
    assert_eq!(body["tax_id"], format!("DE-TAX-{tag}"));
    let interactions = body["interactions"].as_array().unwrap();
    assert_eq!(interactions.len(), 2);
    for item in interactions {
        assert_eq!(item["patient_uuid"], patient_id.to_string());
        assert_eq!(item["patient_id"], format!("PT-{tag}"));
    }
    assert!(
        interactions
            .iter()
            .any(|item| item["kind"] == "appointment")
    );
    assert!(interactions.iter().any(|item| item["kind"] == "leistung"));

    let diagnosing_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-diagnosing")).await;
    seed_patient_diagnosis(
        &pool,
        diagnosing_patient_id,
        provider_id,
        Some(doctor_id),
        None,
        &format!("Doctor diagnosed {tag}"),
    )
    .await;
    let treating_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-treating")).await;
    seed_patient_diagnosis(
        &pool,
        treating_patient_id,
        provider_id,
        None,
        Some(doctor_id),
        &format!("Doctor treating {tag}"),
    )
    .await;

    let (status, doctor_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}/doctors/{doctor_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(doctor_body["patient_count"], 3);
    assert_eq!(doctor_body["appointment_count"], 1);
    assert_eq!(doctor_body["license_number"], format!("LIC-{tag}"));
    assert_eq!(doctor_body["licensing_country"], "DE");
    assert_eq!(doctor_body["licensing_valid_until"], "2027-12-31");
    assert_eq!(doctor_body["languages"][0], "de");
    assert_eq!(doctor_body["languages"][1], "en");
    let doctor_interactions = doctor_body["interactions"].as_array().unwrap();
    assert_eq!(doctor_interactions.len(), 2);
    for item in doctor_interactions {
        assert_eq!(item["patient_uuid"], patient_id.to_string());
        assert_eq!(item["patient_id"], format!("PT-{tag}"));
    }
    assert_eq!(doctor_body["linked_patients"].as_array().unwrap().len(), 3);
    let doctor_patient_ids = doctor_body["linked_patients"]
        .as_array()
        .unwrap()
        .iter()
        .map(|patient| patient["id"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(doctor_patient_ids.contains(&patient_id.to_string()));
    assert!(doctor_patient_ids.contains(&diagnosing_patient_id.to_string()));
    assert!(doctor_patient_ids.contains(&treating_patient_id.to_string()));
}

#[tokio::test]
async fn assigned_interpreter_can_update_response_and_non_assignee_cannot() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interpreter-response");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let assigned_interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let other_interpreter_id = seed_user(&pool, &format!("{tag}-other"), "interpreter").await;

    let appointment_id = seed_appointment_slot(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Appointment {tag}"),
        "planned",
        "2026-04-21",
        "medical",
        Some("10:00"),
        Some("11:00"),
        Some(assigned_interpreter_id),
    )
    .await;

    let assigned_bearer = auth_header_for(assigned_interpreter_id, "interpreter");
    let other_bearer = auth_header_for(other_interpreter_id, "interpreter");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/interpreter-response"),
        &assigned_bearer,
        Some(json!({ "response": "discussion_requested" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["interpreter_response"], "discussion_requested");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/interpreter-response"),
        &assigned_bearer,
        Some(json!({ "response": "accepted" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["interpreter_response"], "accepted");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/interpreter-response"),
        &other_bearer,
        Some(json!({ "response": "declined" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/interpreter-response"),
        &assigned_bearer,
        Some(json!({ "response": "invalid" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

/// The CEO answers a booking in the interpreter's place (owner 2026-11-28):
/// the interpreter said yes or no by phone. The interpreter is told, a
/// clarification stays the interpreter's own question, and the patient card
/// shows each visit with the answer given to it.
#[tokio::test]
async fn the_ceo_answers_a_booking_in_the_interpreters_place() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("ceo-answers-booking");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let manager_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;

    let appointment_id = seed_appointment_slot(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Appointment {tag}"),
        "planned",
        "2027-04-21",
        "medical",
        Some("10:00"),
        Some("11:00"),
        Some(interpreter_id),
    )
    .await;
    let path = format!("/api/v1/appointments/{appointment_id}/interpreter-response");

    let (status, _) = json_request(
        &app,
        "POST",
        &path,
        &auth_header_for(manager_id, "patient_manager"),
        Some(json!({ "response": "accepted" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "POST",
        &path,
        &bearer,
        Some(json!({ "response": "discussion_requested", "comment": "?" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = json_request(
        &app,
        "POST",
        &path,
        &bearer,
        Some(json!({ "response": "accepted" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let response: Option<String> =
        sqlx::query_scalar("SELECT interpreter_response FROM appointments WHERE id = $1")
            .bind(appointment_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(response.as_deref(), Some("accepted"));
    assert_eq!(
        notifications_of(
            &pool,
            interpreter_id,
            "interpreter_booking_accepted_by_staff"
        )
        .await
        .len(),
        1
    );

    // The same answer again tells the interpreter nothing new.
    let (status, _) = json_request(
        &app,
        "POST",
        &path,
        &bearer,
        Some(json!({ "response": "accepted" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        notifications_of(
            &pool,
            interpreter_id,
            "interpreter_booking_accepted_by_staff"
        )
        .await
        .len(),
        1
    );

    // The interpreter reads the answer per visit in the patient card.
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let (status, visits) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/appointments"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{visits}");
    let visit = visits
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == appointment_id.to_string())
        .expect("the booked visit is listed");
    assert_eq!(visit["interpreter_response"], "accepted");
    assert_eq!(visit["interpreter_id"], interpreter_id.to_string());

    let (status, _) = json_request(
        &app,
        "POST",
        &path,
        &bearer,
        Some(json!({ "response": "declined" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let response: Option<String> =
        sqlx::query_scalar("SELECT interpreter_response FROM appointments WHERE id = $1")
            .bind(appointment_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(response.as_deref(), Some("declined"));
    assert_eq!(
        notifications_of(
            &pool,
            interpreter_id,
            "interpreter_booking_declined_by_staff"
        )
        .await
        .len(),
        1
    );
}

async fn notifications_of(pool: &PgPool, user_id: Uuid, kind: &str) -> Vec<Value> {
    sqlx::query_scalar::<_, String>(
        r#"SELECT body FROM user_notifications
           WHERE user_id = $1 AND kind = $2
           ORDER BY created_at, id"#,
    )
    .bind(user_id)
    .bind(kind)
    .fetch_all(pool)
    .await
    .unwrap()
    .iter()
    .map(|body| serde_json::from_str(body).unwrap())
    .collect()
}

#[tokio::test]
async fn interpreter_reports_and_clarifications_notify_whoever_acts_next() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("report-notices");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let outsider_id = seed_user(&pool, &format!("{tag}-outsider"), "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Report notices {tag}"),
        "confirmed",
        "2026-04-21",
    )
    .await;
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": interpreter_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let report_path = format!("/api/v1/appointments/{appointment_id}/report");
    let submit = json!({ "hours": 2.5, "report_text": format!("Report {tag}") });

    let (status, body) = json_request(
        &app,
        "POST",
        &report_path,
        &interpreter_bearer,
        Some(submit.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let submitted = notifications_of(&pool, manager_id, "interpreter_report_submitted").await;
    assert_eq!(submitted.len(), 1);
    assert_eq!(
        submitted[0]["appointment_title"],
        format!("Report notices {tag}")
    );
    assert_eq!(submitted[0]["appointment_date"], "2026-04-21");
    assert_eq!(
        submitted[0]["interpreter_name"],
        format!("interpreter {tag}")
    );
    assert!(
        notifications_of(&pool, outsider_id, "interpreter_report_submitted")
            .await
            .is_empty()
    );
    assert!(
        notifications_of(&pool, admin_id, "interpreter_report_submitted")
            .await
            .is_empty()
    );

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("{report_path}/reject"),
        &bearer,
        Some(json!({ "notes": "Bitte Stunden prüfen" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rejected = notifications_of(&pool, interpreter_id, "interpreter_report_rejected").await;
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0]["notes"], "Bitte Stunden prüfen");

    let (status, body) = json_request(
        &app,
        "POST",
        &report_path,
        &interpreter_bearer,
        Some(submit),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(
        notifications_of(&pool, manager_id, "interpreter_report_submitted")
            .await
            .len(),
        2
    );
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("{report_path}/approve"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let approved = notifications_of(&pool, interpreter_id, "interpreter_report_approved").await;
    assert_eq!(approved.len(), 1);
    assert!(approved[0]["notes"].is_null());

    // A second appointment: the interpreter asks for clarification.
    let second_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Clarification {tag}"),
        "planned",
        "2026-12-01",
    )
    .await;
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{second_id}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": interpreter_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let response_path = format!("/api/v1/appointments/{second_id}/interpreter-response");
    let (status, _) = json_request(
        &app,
        "POST",
        &response_path,
        &interpreter_bearer,
        Some(json!({ "response": "discussion_requested", "comment": "x".repeat(1001) })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = json_request(
        &app,
        "POST",
        &response_path,
        &interpreter_bearer,
        Some(json!({ "response": "discussion_requested", "comment": "  Welche Adresse?  " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let clarification =
        notifications_of(&pool, manager_id, "interpreter_clarification_requested").await;
    assert_eq!(clarification.len(), 1);
    assert_eq!(clarification[0]["comment"], "Welche Adresse?");
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{second_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["interpreter_response_comment"], "Welche Adresse?");

    let (status, _) = json_request(
        &app,
        "POST",
        &response_path,
        &interpreter_bearer,
        Some(json!({ "response": "accepted", "comment": "ignored" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{second_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(detail["interpreter_response"], "accepted");
    assert!(detail["interpreter_response_comment"].is_null(), "{detail}");
}

/// Audit rows of one action on one appointment, oldest first.
async fn appointment_audit(pool: &PgPool, appointment_id: Uuid, action: &str) -> Vec<Value> {
    sqlx::query_scalar::<_, Value>(
        r#"SELECT context FROM audit_log
           WHERE entity_type = 'appointment' AND entity_id = $1 AND action = $2
           ORDER BY id"#,
    )
    .bind(appointment_id)
    .bind(action)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn wait_for_appointment_audit(
    pool: &PgPool,
    appointment_id: Uuid,
    action: &str,
    count: usize,
) -> Vec<Value> {
    support::wait_until(
        &format!("{count} audit row(s) '{action}' for appointment {appointment_id}"),
        || async move { appointment_audit(pool, appointment_id, action).await.len() >= count },
    )
    .await;
    appointment_audit(pool, appointment_id, action).await
}

#[tokio::test]
async fn declined_bookings_notify_the_coordinators_and_status_changes_are_audited() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("declined-booking");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Declined booking {tag}"),
        "planned",
        "2026-12-02",
    )
    .await;
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": interpreter_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let response_path = format!("/api/v1/appointments/{appointment_id}/interpreter-response");
    for _ in 0..2 {
        let (status, body) = json_request(
            &app,
            "POST",
            &response_path,
            &interpreter_bearer,
            Some(json!({ "response": "declined", "comment": "Krank" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    // The coordinator learns about the refusal once, with the reason.
    let declined = notifications_of(&pool, manager_id, "interpreter_booking_declined").await;
    assert_eq!(declined.len(), 1, "{declined:?}");
    assert_eq!(declined[0]["comment"], "Krank");
    assert_eq!(
        declined[0]["appointment_title"],
        format!("Declined booking {tag}")
    );
    assert!(
        notifications_of(&pool, interpreter_id, "interpreter_booking_declined")
            .await
            .is_empty()
    );
    let responses =
        wait_for_appointment_audit(&pool, appointment_id, "interpreter_response", 2).await;
    assert_eq!(responses[0]["from"], "pending");
    assert_eq!(responses[0]["to"], "declined");

    // Every status change leaves an audit row with the old and the new status.
    let manager_bearer = auth_header_for(manager_id, "patient_manager");
    for next in ["confirmed", "cancelled"] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/appointments/{appointment_id}/status"),
            &manager_bearer,
            Some(json!({ "status": next })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{next}: {body}");
    }
    let changes =
        wait_for_appointment_audit(&pool, appointment_id, "update_appointment_status", 2).await;
    assert_eq!(changes[0]["from"], "planned");
    assert_eq!(changes[0]["to"], "confirmed");
    assert_eq!(changes[1]["from"], "confirmed");
    assert_eq!(changes[1]["to"], "cancelled");

    // A cancelled visit closed its reminders and takes no new one.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/reminders"),
        &manager_bearer,
        Some(json!({
            "user_id": manager_id,
            "remind_at": "2026-12-01T09:00:00Z",
            "title": "Too late",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let open_reminders: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM reminders WHERE appointment_id = $1 AND NOT is_completed",
    )
    .bind(appointment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(open_reminders, 0);
}

#[tokio::test]
async fn submitted_interpreter_reports_survive_appointment_changes() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("report-survives");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let first_id = seed_user(&pool, &tag, "interpreter").await;
    let second_id = seed_user(&pool, &format!("{tag}-second"), "interpreter").await;
    let visit_date = (berlin_today() - chrono::Duration::days(3)).to_string();
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Reported visit {tag}"),
        "confirmed",
        &visit_date,
    )
    .await;
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": first_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let first_bearer = auth_header_for(first_id, "interpreter");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &first_bearer,
        Some(json!({ "hours": 2.0, "report_text": format!("Report {tag}") })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // The interpreter who reported the visit cannot decline it any more.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/interpreter-response"),
        &first_bearer,
        Some(json!({ "response": "declined", "comment": "Zu spät" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // Deleting would delete the report waiting for approval.
    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/appointments/{appointment_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // Moving the time keeps the booking confirmed by the report.
    let update_path = format!("/api/v1/appointments/{appointment_id}/update");
    let update = |interpreter_id: Uuid| {
        json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "interpreter_id": interpreter_id,
            "title": format!("Reported visit {tag}"),
            "date": visit_date,
            "time_start": "10:00",
            "time_end": "11:00",
        })
    };
    let (status, body) =
        json_request(&app, "POST", &update_path, &bearer, Some(update(first_id))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let response: Option<String> =
        sqlx::query_scalar("SELECT interpreter_response FROM appointments WHERE id = $1")
            .bind(appointment_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(response.as_deref(), Some("accepted"));

    // Booking another interpreter through the edit form returns the old
    // interpreter's pending report, as the assignment endpoint does.
    let (status, body) =
        json_request(&app, "POST", &update_path, &bearer, Some(update(second_id))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let report_status: String = sqlx::query_scalar(
        "SELECT approval_status FROM interpreter_reports WHERE appointment_id = $1 AND interpreter_id = $2",
    )
    .bind(appointment_id)
    .bind(first_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(report_status, "rejected");
    let rejections = appointment_audit(&pool, appointment_id, "reject_interpreter_report").await;
    assert_eq!(rejections.len(), 1, "{rejections:?}");
    assert_eq!(rejections[0]["reason"], "interpreter_changed");

    // Without an open report the appointment can be deleted again.
    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/appointments/{appointment_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn concierge_reschedules_without_touching_the_interpreter_booking() {
    let Some((app, pool, admin_id, _bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("concierge-keeps-interpreter");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let other_interpreter_id = seed_user(&pool, &format!("{tag}-other"), "interpreter").await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
    let appointment_id = seed_appointment_slot(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Transfer {tag}"),
        "planned",
        "2026-12-05",
        "non_medical",
        Some("09:00"),
        Some("10:00"),
        Some(interpreter_id),
    )
    .await;
    sqlx::query(
        "UPDATE appointments SET provider_id = NULL, doctor_id = NULL, interpreter_response = 'accepted' WHERE id = $1",
    )
    .bind(appointment_id)
    .execute(&pool)
    .await
    .unwrap();

    let concierge_bearer = auth_header_for(concierge_id, "concierge");
    let update_path = format!("/api/v1/appointments/{appointment_id}/update");
    let pool_ref = &pool;
    let booked = move || async move {
        sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT interpreter_id FROM appointments WHERE id = $1",
        )
        .bind(appointment_id)
        .fetch_one(pool_ref)
        .await
        .unwrap()
    };
    for (time_start, interpreter) in [("11:00", Some(interpreter_id)), ("12:00", None)] {
        let mut body = json!({
            "title": format!("Transfer {tag}"),
            "date": "2026-12-05",
            "time_start": time_start,
            "time_end": "13:00",
        });
        if let Some(interpreter) = interpreter {
            body["interpreter_id"] = json!(interpreter);
        }
        let (status, response) =
            json_request(&app, "POST", &update_path, &concierge_bearer, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{time_start}: {response}");
        assert_eq!(booked().await, Some(interpreter_id), "{time_start}");
    }

    let (status, response) = json_request(
        &app,
        "POST",
        &update_path,
        &concierge_bearer,
        Some(json!({
            "title": format!("Transfer {tag}"),
            "date": "2026-12-05",
            "time_start": "14:00",
            "time_end": "15:00",
            "interpreter_id": other_interpreter_id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{response}");
    assert_eq!(booked().await, Some(interpreter_id));
}

#[tokio::test]
async fn cancelling_an_appointment_cancels_its_tasks_and_their_subtasks_with_history() {
    let Some((app, pool, admin_id, _bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("cancel-task-cascade");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Cancelled visit {tag}"),
        "planned",
        "2026-12-03",
    )
    .await;
    let parent_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO tasks (title, assigned_to, assigned_by, patient_id, appointment_id, status)
           VALUES ($1, $2, $3, $4, $5, 'in_progress') RETURNING id"#,
    )
    .bind(format!("Book transfer {tag}"))
    .bind(concierge_id)
    .bind(manager_id)
    .bind(patient_id)
    .bind(appointment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let child_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO tasks (title, assigned_to, assigned_by, patient_id, parent_task_id)
           VALUES ($1, $2, $3, $4, $5) RETURNING id"#,
    )
    .bind(format!("Call the driver {tag}"))
    .bind(concierge_id)
    .bind(manager_id)
    .bind(patient_id)
    .bind(parent_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let done_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO tasks (title, assigned_to, assigned_by, patient_id, appointment_id, status, completed_at)
           VALUES ($1, $2, $3, $4, $5, 'completed', now()) RETURNING id"#,
    )
    .bind(format!("Already done {tag}"))
    .bind(concierge_id)
    .bind(manager_id)
    .bind(patient_id)
    .bind(appointment_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let manager_bearer = auth_header_for(manager_id, "patient_manager");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/status"),
        &manager_bearer,
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    for (task_id, expected) in [
        (parent_id, "cancelled"),
        (child_id, "cancelled"),
        (done_id, "completed"),
    ] {
        let status: String = sqlx::query_scalar("SELECT status FROM tasks WHERE id = $1")
            .bind(task_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status, expected, "{task_id}");
    }
    let history: Vec<(Uuid, Value)> = sqlx::query_as(
        r#"SELECT task_id, payload FROM concierge_operational_task_events
           WHERE task_id = ANY($1) AND event_type = 'status_changed'
           ORDER BY created_at, id"#,
    )
    .bind(vec![parent_id, child_id, done_id])
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(history.len(), 2, "{history:?}");
    for (task_id, payload) in &history {
        assert_eq!(payload["status"], "cancelled");
        assert_eq!(payload["reason"], "appointment_cancelled");
        let previous = if *task_id == parent_id {
            "in_progress"
        } else {
            "open"
        };
        assert_eq!(payload["previous_status"], previous, "{task_id}");
    }
}

#[tokio::test]
async fn tasks_created_from_the_appointment_page_notify_their_assignee() {
    let Some((app, pool, admin_id, _bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("appointment-task-notice");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let manager_id = seed_user(&pool, &tag, "patient_manager").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Task notice {tag}"),
        "planned",
        "2026-12-01",
    )
    .await;
    let manager_bearer = auth_header_for(manager_id, "patient_manager");

    for (assignee, expected) in [(concierge_id, 1_i64), (manager_id, 0_i64)] {
        let (status, body) = json_request(
            &app,
            "POST",
            "/api/v1/tasks",
            &manager_bearer,
            Some(json!({
                "title": "Book the airport pickup",
                "assigned_to": assignee,
                "appointment_id": appointment_id,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let task_id = Uuid::parse_str(body["id"].as_str().unwrap()).unwrap();
        let count: i64 = sqlx::query_scalar(
            r#"SELECT count(*) FROM user_notifications
               WHERE user_id = $1 AND kind = 'operational_task_assigned'
                 AND entity_type = 'concierge_task' AND entity_id = $2"#,
        )
        .bind(assignee)
        .bind(task_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        // Self-assigned work needs no notification.
        assert_eq!(count, expected);
    }
}

#[tokio::test]
async fn assigned_teamlead_can_update_interpreter_response() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("teamlead-interpreter-response");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let teamlead_id = seed_user(&pool, &tag, "teamlead_interpreter").await;

    seed_patient_assignment(&pool, patient_id, teamlead_id, admin_id).await;

    let appointment_id = seed_appointment_slot(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Appointment {tag}"),
        "planned",
        "2026-04-22",
        "medical",
        Some("10:00"),
        Some("11:00"),
        Some(teamlead_id),
    )
    .await;

    let teamlead_bearer = auth_header_for(teamlead_id, "teamlead_interpreter");

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/interpreter-response"),
        &teamlead_bearer,
        Some(json!({ "response": "accepted" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["interpreter_response"], "accepted");
}

#[tokio::test]
async fn patient_profile_nested_endpoints_return_only_linked_records() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-tabs");
    let patient_id = seed_patient(&pool, admin_id, &format!("{tag}-visible")).await;
    let other_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-hidden")).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;

    let case_id = seed_case(
        &pool,
        patient_id,
        admin_id,
        &format!("CASE-{tag}"),
        "open",
        "Visible case",
    )
    .await;
    let hidden_case_id = seed_case(
        &pool,
        other_patient_id,
        admin_id,
        &format!("CASE-{tag}-hidden"),
        "closed",
        "Hidden case",
    )
    .await;

    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("ORD-{tag}"),
        "execution",
        "active",
        "Visible order",
    )
    .await;
    let hidden_order_id = seed_order(
        &pool,
        other_patient_id,
        admin_id,
        &format!("ORD-{tag}-hidden"),
        "closure",
        "completed",
        "Hidden order",
    )
    .await;

    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Visible appointment",
        "planned",
        "2030-01-10",
    )
    .await;
    let hidden_appointment_id = seed_appointment(
        &pool,
        other_patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Hidden appointment",
        "planned",
        "2030-01-11",
    )
    .await;

    let document_id_seed = Uuid::new_v4();
    let document_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO documents (
                id, patient_id, order_id, appointment_id, auto_name, original_filename,
                art, category, status, visibility, is_medical, version_root_document_id,
                version_number, uploaded_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10, $11, $1,
                1, $12
           ) RETURNING id"#,
    )
    .bind(document_id_seed)
    .bind(patient_id)
    .bind(order_id)
    .bind(appointment_id)
    .bind("Visible document")
    .bind("visible.pdf")
    .bind("report")
    .bind("medical")
    .bind("active")
    .bind("released_internal")
    .bind(true)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let hidden_document_id_seed = Uuid::new_v4();
    let hidden_document_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO documents (
                id, patient_id, order_id, appointment_id, auto_name, original_filename,
                art, category, status, visibility, is_medical, version_root_document_id,
                version_number, uploaded_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10, $11, $1,
                1, $12
           ) RETURNING id"#,
    )
    .bind(hidden_document_id_seed)
    .bind(other_patient_id)
    .bind(hidden_order_id)
    .bind(hidden_appointment_id)
    .bind("Hidden document")
    .bind("hidden.pdf")
    .bind("report")
    .bind("medical")
    .bind("active")
    .bind("released_internal")
    .bind(true)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let contract_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO framework_contracts (
                patient_id, contract_number, signed_at, status, created_by
           ) VALUES (
                $1, $2, $3, $4, $5
           ) RETURNING id"#,
    )
    .bind(patient_id)
    .bind(format!("FC-{tag}"))
    .bind(parse_utc_datetime("2030-01-12T09:00:00Z"))
    .bind("signed")
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let hidden_contract_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO framework_contracts (
                patient_id, contract_number, signed_at, status, created_by
           ) VALUES (
                $1, $2, $3, $4, $5
           ) RETURNING id"#,
    )
    .bind(other_patient_id)
    .bind(format!("FC-{tag}-hidden"))
    .bind(parse_utc_datetime("2030-01-13T09:00:00Z"))
    .bind("signed")
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
                order_id, patient_id, invoice_number, invoice_type, status,
                issued_at, due_date, total_net, total_vat, total_gross, line_items, created_by
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10, $11, $12
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-{tag}"))
    .bind("final")
    .bind("sent")
    .bind(parse_utc_datetime("2030-01-14T10:00:00Z"))
    .bind(parse_date("2030-01-31"))
    .bind(100.0_f64)
    .bind(19.0_f64)
    .bind(119.0_f64)
    .bind(json!([]))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let hidden_invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
                order_id, patient_id, invoice_number, invoice_type, status,
                issued_at, due_date, total_net, total_vat, total_gross, line_items, created_by
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10, $11, $12
           ) RETURNING id"#,
    )
    .bind(hidden_order_id)
    .bind(other_patient_id)
    .bind(format!("INV-{tag}-hidden"))
    .bind("final")
    .bind("sent")
    .bind(parse_utc_datetime("2030-01-15T10:00:00Z"))
    .bind(parse_date("2030-01-31"))
    .bind(100.0_f64)
    .bind(19.0_f64)
    .bind(119.0_f64)
    .bind(json!([]))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (status, cases_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/cases"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cases = cases_body.as_array().expect("cases array");
    assert_eq!(cases.len(), 1);
    assert_eq!(cases[0]["id"], case_id.to_string());
    assert_ne!(cases[0]["id"], hidden_case_id.to_string());

    let (status, orders_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/orders"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let orders = orders_body.as_array().expect("orders array");
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0]["id"], order_id.to_string());
    assert_ne!(orders[0]["id"], hidden_order_id.to_string());

    let (status, appointments_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/appointments"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let appointments = appointments_body.as_array().expect("appointments array");
    assert_eq!(appointments.len(), 1);
    assert_eq!(appointments[0]["id"], appointment_id.to_string());
    assert_ne!(appointments[0]["id"], hidden_appointment_id.to_string());

    let (status, documents_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/documents"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let documents = documents_body.as_array().expect("documents array");
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0]["id"], document_id.to_string());
    assert_eq!(documents[0]["is_medical"], true);
    assert_ne!(documents[0]["id"], hidden_document_id.to_string());

    let (status, contracts_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/framework-contracts"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let contracts = contracts_body.as_array().expect("contracts array");
    assert_eq!(contracts.len(), 1);
    assert_eq!(contracts[0]["id"], contract_id.to_string());
    assert_ne!(contracts[0]["id"], hidden_contract_id.to_string());

    let (status, invoices_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/invoices"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let invoices = invoices_body.as_array().expect("invoices array");
    assert_eq!(invoices.len(), 1);
    assert_eq!(invoices[0]["id"], invoice_id.to_string());
    assert_ne!(invoices[0]["id"], hidden_invoice_id.to_string());
}

#[tokio::test]
async fn patient_relations_crud_round_trip() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-relations");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let related_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-linked")).await;

    let (status, created_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/relations"),
        &bearer,
        Some(json!({
            "related_patient_id": related_patient_id,
            "related_name": "Primary relative",
            "relation_type": "parent",
            "is_emergency_contact": true,
            "phone": "+49 111 222",
            "notes": "Reachable after 18:00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let relation_id = Uuid::parse_str(created_body["id"].as_str().unwrap()).unwrap();

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/relations"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let relations = list_body.as_array().expect("relations array");
    assert_eq!(relations.len(), 1);
    assert_eq!(relations[0]["relation_type"], "parent");
    assert_eq!(
        relations[0]["related_patient_id"],
        related_patient_id.to_string()
    );

    let (status, updated_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/relations/{relation_id}/update"),
        &bearer,
        Some(json!({
            "related_patient_id": related_patient_id,
            "related_name": "Updated relative",
            "relation_type": "caregiver",
            "is_emergency_contact": false,
            "phone": "+49 333 444",
            "notes": "Updated note"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated_body["relation_type"], "caregiver");
    assert_eq!(updated_body["related_name"], "Updated relative");

    let (status, delete_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/relations/{relation_id}/delete"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(delete_body["ok"], true);

    let (status, list_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/relations"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_body.as_array().expect("relations array").len(), 0);
}

#[tokio::test]
async fn patient_relation_reverse_row_follows_create_update_and_delete() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    // Client list 2026-12-10: linking patient A to patient B names A back on
    // B's record, and that row follows A's edits and the delete.
    let tag = unique_tag("patient-relation-reverse");
    let husband_id = seed_patient(&pool, admin_id, &tag).await;
    let wife_id = seed_patient(&pool, admin_id, &format!("{tag}-wife")).await;
    sqlx::query("UPDATE patients SET gender = 'male' WHERE id = $1")
        .bind(husband_id)
        .execute(&pool)
        .await
        .unwrap();

    let reverse_rows = |pool: PgPool| async move {
        sqlx::query_as::<_, (String, String)>(
            "SELECT relation_type, related_name FROM patient_relations
             WHERE patient_id = $1 AND related_patient_id = $2",
        )
        .bind(wife_id)
        .bind(husband_id)
        .fetch_all(&pool)
        .await
        .unwrap()
    };

    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{husband_id}/relations"),
        &bearer,
        Some(json!({
            "related_patient_id": wife_id,
            "related_name": "Wife",
            "relation_type": "wife",
            "phone": "+49 111 222"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let relation_id = created["id"].as_str().unwrap().to_string();
    let rows = reverse_rows(pool.clone()).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "husband");
    assert_eq!(rows[0].1, format!("First {tag} Last {tag}"));

    let update = |relation_type: &str| {
        json!({
            "related_name": "Wife",
            "relation_type": relation_type,
            "phone": "+49 111 222"
        })
    };
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{husband_id}/relations/{relation_id}/update"),
        &bearer,
        Some(update("sibling")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rows = reverse_rows(pool.clone()).await;
    assert_eq!(
        rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        ["sibling"]
    );

    // A type that names nobody back takes the reverse row away.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{husband_id}/relations/{relation_id}/update"),
        &bearer,
        Some(update("caregiver")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(reverse_rows(pool.clone()).await.is_empty());

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{husband_id}/relations/{relation_id}/update"),
        &bearer,
        Some(update("child")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rows = reverse_rows(pool.clone()).await;
    assert_eq!(
        rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        ["parent"]
    );

    let audited: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log
         WHERE entity_id = $1 AND action IN ('add_reverse_patient_relation',
               'update_reverse_patient_relation', 'delete_reverse_patient_relation')",
    )
    .bind(wife_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 4);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{husband_id}/relations/{relation_id}/delete"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // A parent row carries the other record's representation: it stays.
    let rows = reverse_rows(pool.clone()).await;
    assert_eq!(
        rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        ["parent"]
    );
    sqlx::query("DELETE FROM patient_relations WHERE patient_id = $1")
        .bind(wife_id)
        .execute(&pool)
        .await
        .unwrap();

    // A row the other record keeps for itself is never overwritten.
    sqlx::query(
        "INSERT INTO patient_relations (patient_id, related_patient_id, related_name, relation_type)
         VALUES ($1, $2, 'Own row', 'friend')",
    )
    .bind(wife_id)
    .bind(husband_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{husband_id}/relations"),
        &bearer,
        Some(json!({
            "related_patient_id": wife_id,
            "related_name": "Wife",
            "relation_type": "spouse"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let rows = reverse_rows(pool.clone()).await;
    assert_eq!(rows, vec![("friend".to_string(), "Own row".to_string())]);
}

#[tokio::test]
async fn patient_relation_accepts_friend_type() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    // "friend" is offered by the relationship editor and allowed by the backend
    // validator; the DB CHECK constraint must accept it too (regression: it used to
    // violate the constraint and fail with a generic "creation error").
    let tag = unique_tag("patient-relation-friend");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    let (status, created_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/relations"),
        &bearer,
        Some(json!({
            "related_name": "Best friend",
            "relation_type": "friend",
            "is_emergency_contact": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created_body}");
    assert_eq!(created_body["relation_type"], "friend");
}

#[tokio::test]
async fn patient_relation_accepts_standalone_emergency_contact() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-relation-emergency");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;

    let (status, created_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/relations"),
        &bearer,
        Some(json!({
            "related_name": "Emergency Contact",
            "relation_type": "caregiver",
            "is_emergency_contact": true,
            "phone": "+49 30 111222",
            "notes": "Standalone non-patient contact"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created_body}");
    assert_eq!(created_body["related_patient_id"], Value::Null);
    assert_eq!(created_body["related_name"], "Emergency Contact");
    assert_eq!(created_body["relation_type"], "caregiver");
    assert_eq!(created_body["is_emergency_contact"], true);
    assert_eq!(created_body["phone"], "+49 30 111222");
}

#[tokio::test]
async fn patient_profile_updates_structured_legal_status() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-legal-status");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    // DSGVO consent and the confidentiality release follow signed documents
    // only (owner decision 2026-10-12); the profile save re-sends them
    // unchanged.
    support::seed_signed_consent_document(&pool, patient_id, "dsgvo", admin_id).await;
    support::seed_signed_consent_document(&pool, patient_id, "confidentiality_release", admin_id)
        .await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &bearer,
        Some(json!({
            "legal_status": {
                "dsgvo_signed": true,
                "confidentiality_release_signed": true,
                "identity_verified": true,
                "document_pack_complete": false,
                "compliance_completed": false,
                "contract_status": "sent",
                "notes": "Waiting for signed framework package"
            },
            "functional_labels": ["vip", "high_risk"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    let (status, detail_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_body["legal_status"]["dsgvo_signed"], true);
    assert_eq!(
        detail_body["legal_status"]["confidentiality_release_signed"],
        true
    );
    assert_eq!(detail_body["legal_status"]["identity_verified"], true);
    assert_eq!(detail_body["legal_status"]["document_pack_complete"], false);
    assert_eq!(detail_body["legal_status"]["compliance_completed"], false);
    assert_eq!(detail_body["legal_status"]["contract_status"], "sent");
    assert_eq!(
        detail_body["legal_status"]["notes"],
        "Waiting for signed framework package"
    );
    for kind in ["dsgvo", "confidentiality_release"] {
        let evidence = &detail_body["legal_status_evidence"][kind];
        assert_eq!(evidence["state"], "signed", "{kind}: {evidence}");
        assert_eq!(evidence["signed_document"]["source"], "paper_signature");
    }
    assert_eq!(detail_body["functional_labels"][0], "vip");
    assert_eq!(detail_body["functional_labels"][1], "high_risk");
}

#[tokio::test]
async fn patient_manager_can_export_patient_dsgvo_bundle() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-dsgvo-export");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query("UPDATE patients SET functional_labels = $2 WHERE id = $1")
        .bind(patient_id)
        .bind(vec!["complex_coordination".to_string()])
        .execute(&pool)
        .await
        .unwrap();
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/admin/compliance/patient/{patient_id}/export"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["export_type"], "DSGVO Art. 15 - Right of Access");
    assert_eq!(body["patient"]["id"], patient_id.to_string());
    assert_eq!(
        body["patient"]["functional_labels"][0],
        "complex_coordination"
    );
    assert!(body["appointments"].is_array());
    assert!(body["cases"].is_array());
    assert!(body["orders"].is_array());
    assert!(body["assignments"].is_array());
}

#[tokio::test]
async fn patient_manager_can_download_patient_dsgvo_bundle_as_zip() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-dsgvo-export-zip");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, bytes) = bytes_request(
        &app,
        "GET",
        &format!("/api/v1/admin/compliance/patient/{patient_id}/export?format=zip"),
        &pm_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        bytes.starts_with(b"PK"),
        "zip bundle should start with PK signature"
    );

    support::wait_until("patient dsgvo export audit row", || async {
        let count: i64 = sqlx::query_scalar(
            r#"SELECT count(*)
               FROM audit_log
               WHERE entity_type = 'patient'
                 AND entity_id = $1
                 AND action = 'dsgvo_data_export'"#,
        )
        .bind(patient_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        count >= 1
    })
    .await;
    let audit_count: i64 = sqlx::query_scalar(
        r#"SELECT count(*)
           FROM audit_log
           WHERE entity_type = 'patient'
             AND entity_id = $1
             AND action = 'dsgvo_data_export'"#,
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(audit_count >= 1);
}

#[tokio::test]
async fn patient_timeline_includes_compliance_audit_events() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-compliance-timeline");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    // DSGVO consent follows a signed document only (owner decision
    // 2026-10-12); the contract status is a legal-status change on its own.
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &bearer,
        Some(json!({
            "legal_status": {
                "compliance_completed": false,
                "contract_status": "pending"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/admin/compliance/patient/{patient_id}/export"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    support::wait_until("patient dsgvo export audit row for timeline", || async {
        let count: i64 = sqlx::query_scalar(
            r#"SELECT count(*)
               FROM audit_log
               WHERE entity_type = 'patient'
                 AND entity_id = $1
                 AND action = 'dsgvo_data_export'"#,
        )
        .bind(patient_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        count >= 1
    })
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let items = body["items"].as_array().expect("timeline array");
    assert!(
        items.iter().any(|item| {
            item["entity_type"] == "compliance"
                && item["title"] == "Legal/compliance status updated"
        }),
        "expected compliance status update event in patient timeline"
    );
    assert!(
        items.iter().any(|item| {
            item["entity_type"] == "compliance" && item["title"] == "DSGVO data export"
        }),
        "expected dsgvo export event in patient timeline"
    );
}

/// QA B-26: a phone change saved through the profile editor (which re-sends
/// the unchanged legal status) is a "profile updated" event naming the
/// field, never a legal-status change; the audit keeps field names only.
#[tokio::test]
async fn profile_edit_names_the_changed_fields_and_is_no_legal_status_change() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("profile-edit-timeline");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let unchanged_legal_status = json!({
        "dsgvo_signed": false,
        "confidentiality_release_signed": false,
        "identity_verified": false,
        "document_pack_complete": false,
        "compliance_completed": false,
        "contract_status": "not_started",
        "notes": null
    });

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &bearer,
        Some(json!({
            "first_name": format!("First {tag}"),
            "last_name": format!("Last {tag}"),
            "birth_date": "1990-01-01",
            "gender": "diverse",
            "phone_primary": "+49 30 7654321",
            "legal_status": unchanged_legal_status,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    support::wait_until("update_patient audit row with changed fields", || async {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_log
             WHERE action = 'update_patient' AND entity_type = 'patient' AND entity_id = $1",
        )
        .bind(patient_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        count >= 1
    })
    .await;
    let (context, old_value, new_value): (Value, Option<Value>, Option<Value>) = sqlx::query_as(
        "SELECT context, old_value, new_value FROM audit_log
             WHERE action = 'update_patient' AND entity_type = 'patient' AND entity_id = $1
             ORDER BY created_at DESC LIMIT 1",
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        context["changed_fields"],
        json!(["phone_primary"]),
        "{context}"
    );
    assert_eq!(context["legal_status_updated"], false);
    assert_eq!(context["legal_status_changed_keys"], json!([]));
    // No copy of the patient's data in the append-only log.
    assert!(old_value.is_none() && new_value.is_none());
    assert!(!context.to_string().contains("7654321"));

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().expect("timeline array");
    assert!(
        items.iter().any(|item| item["entity_type"] == "patient"
            && item["category"] == "profile"
            && item["title"] == "Profile updated: phone_primary"),
        "{items:?}"
    );
    assert!(
        items
            .iter()
            .all(|item| item["title"] != "Legal/compliance status updated"),
        "{items:?}"
    );
}

/// QA 2026-10-12 B2-13: the profile editor saves a record that has a
/// nationality but no citizenship list and no contact rows with the
/// citizenship filled from the nationality and the phone and e-mail as
/// contacts. Changing only the phone names only the phone — not
/// "Citizenships, Contacts, Phone".
#[tokio::test]
async fn editor_phone_change_of_an_older_record_names_only_the_phone() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("profile-edit-older-record");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        "UPDATE patients
         SET nationality = 'DE', phone_primary = '+49 30 1234567',
             email = 'anna.muster@example.com'
         WHERE id = $1",
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &bearer,
        Some(json!({
            "first_name": format!("First {tag}"),
            "last_name": format!("Last {tag}"),
            "birth_date": "1990-01-01",
            "gender": "diverse",
            "phone_primary": "+49 30 7654321",
            "email": "anna.muster@example.com",
            "contacts": [
                { "contact_kind": "phone", "contact_type": "private", "value": "+49 30 7654321", "is_primary": true, "notes": "" },
                { "contact_kind": "email", "contact_type": "private", "value": "anna.muster@example.com", "is_primary": true, "notes": "" }
            ],
            "nationality": "DE",
            "citizenships": ["DE"],
            "languages": [],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    support::wait_until("update_patient audit row of the editor save", || async {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_log
             WHERE action = 'update_patient' AND entity_type = 'patient' AND entity_id = $1",
        )
        .bind(patient_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        count >= 1
    })
    .await;
    let context: Value = sqlx::query_scalar(
        "SELECT context FROM audit_log
             WHERE action = 'update_patient' AND entity_type = 'patient' AND entity_id = $1
             ORDER BY created_at DESC LIMIT 1",
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        context["changed_fields"],
        json!(["phone_primary"]),
        "{context}"
    );
}

/// Profile saves audited before the timeline named the changed fields (no
/// `changed_fields`, `legal_status_updated` set on every save of the editor)
/// read as a plain profile edit; a legacy save that changed the contract
/// status still reads as a legal-status change.
#[tokio::test]
async fn legacy_profile_saves_read_as_profile_edits_unless_the_legal_status_changed() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("legacy-profile-timeline");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"INSERT INTO audit_log (user_id, action, entity_type, entity_id, context, created_at)
           VALUES
                ($1, 'update_patient', 'patient', $2,
                 '{"legal_status_updated":true,"contract_status":"not_started","compliance_completed":false}'::jsonb,
                 now() - interval '30 minute'),
                ($1, 'update_patient', 'patient', $2,
                 '{"legal_status_updated":true,"contract_status":"not_started","compliance_completed":false}'::jsonb,
                 now() - interval '20 minute'),
                ($1, 'update_patient', 'patient', $2,
                 '{"legal_status_updated":true,"contract_status":"signed","compliance_completed":false}'::jsonb,
                 now() - interval '10 minute')"#,
    )
    .bind(admin_id)
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().expect("timeline array");
    let profile_rows = items
        .iter()
        .filter(|item| {
            item["entity_type"] == "patient"
                && item["category"] == "profile"
                && item["title"] == "Profile updated:"
        })
        .count();
    let legal_rows = items
        .iter()
        .filter(|item| {
            item["entity_type"] == "compliance"
                && item["category"] == "legal_status"
                && item["title"] == "Legal/compliance status updated"
        })
        .count();
    assert_eq!(profile_rows, 2, "{items:?}");
    assert_eq!(legal_rows, 1, "{items:?}");
}

#[tokio::test]
async fn patient_timeline_aggregates_events_in_descending_order() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-timeline");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;

    let case_id = seed_case(
        &pool,
        patient_id,
        admin_id,
        &format!("CASE-{tag}"),
        "open",
        "Timeline case",
    )
    .await;
    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("ORD-{tag}"),
        "execution",
        "active",
        "Timeline order",
    )
    .await;
    let service_id =
        seed_leistung_returning_id(&pool, order_id, provider_id, doctor_id, "Delivered service")
            .await;
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        "Timeline appointment",
        "planned",
        "2030-01-03",
    )
    .await;
    let document_id_seed = Uuid::new_v4();
    let document_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO documents (
                id, patient_id, order_id, appointment_id, auto_name, original_filename,
                art, category, status, visibility, is_medical, version_root_document_id,
                version_number, uploaded_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10, $11, $1,
                1, $12
           ) RETURNING id"#,
    )
    .bind(document_id_seed)
    .bind(patient_id)
    .bind(order_id)
    .bind(appointment_id)
    .bind("Bloodwork summary")
    .bind("bloodwork.pdf")
    .bind("report")
    .bind("lab")
    .bind("active")
    .bind("released_internal")
    .bind(true)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let contract_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO framework_contracts (
                patient_id, contract_number, signed_at, status, created_by
           ) VALUES (
                $1, $2, $3, $4, $5
           ) RETURNING id"#,
    )
    .bind(patient_id)
    .bind(format!("FC-{tag}"))
    .bind(parse_utc_datetime("2030-01-05T08:00:00Z"))
    .bind("signed")
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
                order_id, patient_id, invoice_number, invoice_type, status,
                issued_at, due_date, total_net, total_vat, total_gross, line_items, created_by
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10, $11, $12
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-{tag}"))
    .bind("final")
    .bind("sent")
    .bind(parse_utc_datetime("2030-01-06T08:00:00Z"))
    .bind(parse_date("2030-01-20"))
    .bind(100.0_f64)
    .bind(19.0_f64)
    .bind(119.0_f64)
    .bind(json!([]))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query("UPDATE cases SET created_at = '2030-01-01T08:00:00Z' WHERE id = $1")
        .bind(case_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE orders SET created_at = '2030-01-02T08:00:00Z' WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE order_leistungen SET created_at = '2030-01-04T08:00:00Z' WHERE id = $1")
        .bind(service_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE documents SET created_at = '2030-01-07T08:00:00Z' WHERE id = $1")
        .bind(document_id)
        .execute(&pool)
        .await
        .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline?limit=7&offset=0"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["total"].as_i64().unwrap_or_default() >= 7);
    assert_eq!(body["limit"].as_i64().unwrap_or_default(), 7);
    let items = body["items"].as_array().expect("timeline array");
    assert!(items.len() >= 7);
    assert_eq!(items[0]["entity_type"], "document");
    assert_eq!(items[0]["entity_id"], document_id.to_string());
    assert_eq!(items[1]["entity_type"], "invoice");
    assert_eq!(items[1]["entity_id"], invoice_id.to_string());
    assert_eq!(items[2]["entity_type"], "contract");
    assert_eq!(items[2]["entity_id"], contract_id.to_string());
    assert_eq!(items[3]["entity_type"], "service");
    assert_eq!(items[3]["entity_id"], service_id.to_string());
    assert_eq!(items[4]["entity_type"], "appointment");
    assert_eq!(items[4]["entity_id"], appointment_id.to_string());
    assert_eq!(items[5]["entity_type"], "order");
    assert_eq!(items[5]["entity_id"], order_id.to_string());
    assert_eq!(items[6]["entity_type"], "case");
    assert_eq!(items[6]["entity_id"], case_id.to_string());
}

#[tokio::test]
async fn patient_service_report_aggregates_order_leistungen_and_respects_rbac() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-service-report");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("ORD-SVC-{tag}"),
        "execution",
        "active",
        "Service report order",
    )
    .await;

    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");

    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    let approved_service_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, currency, vat_rate,
                is_cost_passthrough, provider_id, doctor_id, status, notes,
                delivered_at, approved_by, approved_at
           ) VALUES (
                $1, $2, $3, $4, 'EUR', $5,
                $6, $7, $8, 'approved', $9,
                $10, $11, $12
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind("Interpreter escort")
    .bind(2.0_f64)
    .bind(50.0_f64)
    .bind(20.0_f64)
    .bind(true)
    .bind(provider_id)
    .bind(doctor_id)
    .bind("Requires reimbursement")
    .bind(parse_utc_datetime("2030-02-03T10:00:00Z"))
    .bind(admin_id)
    .bind(parse_utc_datetime("2030-02-04T10:00:00Z"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let delivered_service_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, currency, vat_rate,
                is_cost_passthrough, provider_id, doctor_id, status, notes, delivered_at
           ) VALUES (
                $1, $2, $3, $4, 'EUR', $5,
                $6, $7, $8, 'delivered', $9, $10
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind("Transport support")
    .bind(1.0_f64)
    .bind(80.0_f64)
    .bind(25.0_f64)
    .bind(false)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(Option::<String>::None)
    .bind(parse_utc_datetime("2030-02-05T09:30:00Z"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/service-report"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["patient_id"], patient_id.to_string());
    assert_eq!(body["summary"]["service_count"], 2);
    assert_eq!(body["summary"]["delivered_count"], 2);
    assert_eq!(body["summary"]["approved_count"], 1);
    // The pass-through line is re-billed at 0 % whatever VAT it was bought
    // with: 100 (80 + 25 %) + 100 (2 × 50, no VAT).
    assert_eq!(body["summary"]["total_gross"], "200");
    assert_eq!(
        body["summary"]["first_service_at"],
        "2030-02-04T10:00:00+00:00"
    );
    assert_eq!(
        body["summary"]["last_service_at"],
        "2030-02-05T09:30:00+00:00"
    );

    let items = body["items"].as_array().expect("service-report items");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], delivered_service_id.to_string());
    assert_eq!(items[0]["description"], "Transport support");
    assert_eq!(items[0]["status"], "delivered");
    assert_eq!(items[0]["line_net"], "80");
    assert_eq!(items[0]["line_vat"], "20");
    assert_eq!(items[0]["line_gross"], "100");
    assert_eq!(items[0]["order_id"], order_id.to_string());
    assert_eq!(items[0]["provider_id"], provider_id.to_string());
    assert_eq!(items[0]["doctor_id"], doctor_id.to_string());
    assert_eq!(items[0]["provider_name"], format!("Clinic {tag}"));
    assert_eq!(items[0]["doctor_name"], format!("Doctor {tag}"));
    assert_eq!(items[0]["is_cost_passthrough"], false);
    assert!(items[0]["approved_at"].is_null());

    assert_eq!(items[1]["id"], approved_service_id.to_string());
    assert_eq!(items[1]["description"], "Interpreter escort");
    assert_eq!(items[1]["status"], "approved");
    assert_eq!(items[1]["quantity"], "2");
    assert_eq!(items[1]["unit_price"], "50");
    assert_eq!(items[1]["line_net"], "100");
    assert_eq!(items[1]["vat_rate"], "0");
    assert_eq!(items[1]["line_vat"], "0");
    assert_eq!(items[1]["line_gross"], "100");
    assert_eq!(items[1]["currency"], "EUR");
    assert_eq!(items[1]["order_number"], format!("ORD-SVC-{tag}"));
    assert_eq!(items[1]["is_cost_passthrough"], true);
    assert_eq!(items[1]["notes"], "Requires reimbursement");
    assert_eq!(items[1]["approved_at"], "2030-02-04T10:00:00+00:00");

    let (status, billing_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/service-report"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(billing_body["summary"]["service_count"], 2);

    let (status, forbidden_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/service-report"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(forbidden_body["message"], "Insufficient permissions");
}

// --- EPIC 2: Partnerkliniken / Service Providers --------------------------------------------
// The block below cements Excel rows 8, 9, 14, 17 and the PM/Concierge non-medical handoff:
// create+round-trip via API (instead of the SQL-only seed helpers above), validation negatives,
// role enforcement on POST, kooperationsvertrag JSONB visibility for Billing, and the
// provider-level filters that the existing `providers_list_supports_country_and_doctor_filters`
// suite did not exercise (fachbereich, city, has_contract).

#[tokio::test]
async fn pm_can_create_provider_doctor_and_service_via_api_and_round_trip() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-create-roundtrip");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let kooperationsvertrag = json!({
        "valid_from": "2026-01-01",
        "valid_until": "2027-12-31",
        "discount_pct": 12.5,
        "payment_terms_days": 30,
        "billing_contact": "billing@clinic-roundtrip.example",
    });

    let (status, create_body) = json_request(
        &app,
        "POST",
        "/api/v1/providers",
        &pm_bearer,
        Some(json!({
            "name": format!("Clinic API {tag}"),
            "provider_type": "medical",
            "legal_name": format!("Clinic API {tag} GmbH"),
            "tax_id": format!("DE-TAX-{tag}"),
            "address_street": "Hauptstr. 1",
            "address_city": "Berlin",
            "address_zip": "10115",
            "address_country": "Germany",
            "phone": "+49 30 1112233",
            "email": format!("info-{tag}@clinic-api.example"),
            "contacts": [
                {
                    "contact_kind": "phone",
                    "contact_type": "work",
                    "label": "Reception",
                    "department": "front desk",
                    "value": "+49 30 1112233",
                    "is_primary": true
                },
                {
                    "contact_kind": "email",
                    "contact_type": "department",
                    "label": "Coordination",
                    "department": "international office",
                    "value": format!("info-{tag}@clinic-api.example"),
                    "is_primary": true
                }
            ],
            "website": "https://clinic-api.example",
            "opening_hours": "Mo-Fr 08:00-17:00",
            "fachbereich": "Cardiology",
            "specializations": ["Cardiology", "Neurology"],
            "organization_level": "organization",
            "kooperationsvertrag": kooperationsvertrag.clone(),
            "notes": "Created via PM happy-path round-trip test",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let provider_id = Uuid::parse_str(create_body["id"].as_str().unwrap()).unwrap();

    let (status, specialization_list) = json_request(
        &app,
        "GET",
        "/api/v1/providers/specializations?include_inactive=true",
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        specialization_list
            .as_array()
            .expect("specialization list")
            .iter()
            .any(|row| row["code"] == "cardiology")
    );

    let managed_specialization_code = format!("managed_specialization_{}", tag.replace('-', "_"));
    let (status, specialization_body) = json_request(
        &app,
        "POST",
        "/api/v1/providers/specializations",
        &pm_bearer,
        Some(json!({
            "code": managed_specialization_code,
            "name_en": format!("Managed specialization {tag}"),
            "name_de": format!("Verwaltete Spezialisierung {tag}"),
            "name_ru": format!("Managed specialization RU {tag}"),
            "sort_order": 18,
            "is_active": true,
            "anamnesis_template": "  B-Symptomatik:\r\n- Fieber:\r\n- Nachtschweiß:  ",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let managed_specialization_id =
        Uuid::parse_str(specialization_body["id"].as_str().unwrap()).unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/specializations/{managed_specialization_id}/update"),
        &pm_bearer,
        Some(json!({
            "name_en": format!("Managed specialization updated {tag}"),
            "name_de": format!("Verwaltete Spezialisierung aktualisiert {tag}"),
            "name_ru": format!("Managed specialization RU updated {tag}"),
            "sort_order": 19,
            "is_active": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // An update without the key keeps the anamnesis template; an explicit null clears it.
    let managed_specialization_template = |list: &Value| {
        list.as_array()
            .expect("specialization list")
            .iter()
            .find(|row| row["code"] == managed_specialization_code)
            .expect("managed specialization")["anamnesis_template"]
            .clone()
    };
    let (status, listed) = json_request(
        &app,
        "GET",
        "/api/v1/providers/specializations?include_inactive=true",
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        managed_specialization_template(&listed),
        "B-Symptomatik:\n- Fieber:\n- Nachtschweiß:"
    );
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/specializations/{managed_specialization_id}/update"),
        &pm_bearer,
        Some(json!({
            "name_en": format!("Managed specialization updated {tag}"),
            "name_de": format!("Verwaltete Spezialisierung aktualisiert {tag}"),
            "name_ru": format!("Managed specialization RU updated {tag}"),
            "sort_order": 19,
            "is_active": true,
            "anamnesis_template": null,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, listed) = json_request(
        &app,
        "GET",
        "/api/v1/providers/specializations?include_inactive=true",
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(managed_specialization_template(&listed).is_null());

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/specializations/{managed_specialization_id}/deactivate"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, active_specializations) = json_request(
        &app,
        "GET",
        "/api/v1/providers/specializations",
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !active_specializations
            .as_array()
            .expect("active specialization list")
            .iter()
            .any(|row| row["code"] == managed_specialization_code)
    );

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/specializations/{managed_specialization_id}/activate"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let managed_work_type_code = format!("managed_work_type_{}", tag.replace('-', "_"));
    let (status, work_type_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/specializations/{managed_specialization_id}/work-types"),
        &pm_bearer,
        Some(json!({
            "code": managed_work_type_code,
            "name_de": format!("Leistungsart {tag}"),
            "name_ru": format!("Вид работы {tag}"),
            "min_price_eur": 100,
            "max_price_eur": 200,
            "duration_hours": 2,
            "sort_order": 10,
            "is_active": true,
            "descriptions": [],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let managed_work_type_id = Uuid::parse_str(work_type_body["id"].as_str().unwrap()).unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/providers/specializations/{managed_specialization_id}/work-types/{managed_work_type_id}/deactivate"
        ),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, active_work_types) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/specializations/{managed_specialization_id}/work-types"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !active_work_types
            .as_array()
            .expect("active work type list")
            .iter()
            .any(|row| row["id"] == managed_work_type_id.to_string())
    );

    let (status, _) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/providers/specializations/{managed_specialization_id}/work-types/{managed_work_type_id}/activate"
        ),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, active_work_types) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/specializations/{managed_specialization_id}/work-types"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        active_work_types
            .as_array()
            .expect("active work type list")
            .iter()
            .any(|row| row["id"] == managed_work_type_id.to_string())
    );

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/specializations/{managed_specialization_id}/delete"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, specialization_list_after_delete) = json_request(
        &app,
        "GET",
        "/api/v1/providers/specializations?include_inactive=true",
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !specialization_list_after_delete
            .as_array()
            .expect("specialization list")
            .iter()
            .any(|row| row["code"] == managed_specialization_code)
    );

    let (status, doctor_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/doctors"),
        &pm_bearer,
        Some(json!({
            "name": format!("Dr Roundtrip {tag}"),
            "first_name": "Roundtrip",
            "last_name": tag.to_string(),
            "title": "Prof.",
            "role_code": "chefarzt",
            "gender": "female",
            "opening_hours": "Mon-Fri 09:00-16:00",
            "fachbereich": "Cardiology",
            "specializations": ["Cardiology", "Internal medicine"],
            "languages": ["de", "en", "uk"],
            "phone": "+49 30 4445566",
            "email": format!("dr-{}@clinic-api.example", &tag[tag.len() - 12..]),
            "contacts": [
                {
                    "contact_kind": "phone",
                    "contact_type": "work",
                    "value": "+49 30 4445566",
                    "is_primary": true
                },
                {
                    "contact_kind": "email",
                    "contact_type": "work",
                    "value": format!("dr-{}@clinic-api.example", &tag[tag.len() - 12..]),
                    "is_primary": true
                },
                {
                    "contact_kind": "phone",
                    "contact_type": "private",
                    "value": "+49 170 000000",
                    "is_primary": false
                }
            ],
            "license_number": format!("LIC-{tag}"),
            "licensing_country": "DE",
            "licensing_valid_until": "2028-06-30",
            "notes": "Senior consultant",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let doctor_id = Uuid::parse_str(doctor_body["id"].as_str().unwrap()).unwrap();

    let (status, target_doctor_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/doctors"),
        &pm_bearer,
        Some(json!({
            "name": format!("Dr Target {tag}"),
            "first_name": "Target",
            "last_name": tag.to_string(),
            "title": "Dr. med.",
            "gender": "male",
            "languages": ["de"],
            "contacts": [],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let target_doctor_id = Uuid::parse_str(target_doctor_body["id"].as_str().unwrap()).unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/doctors/{doctor_id}/relationships"),
        &pm_bearer,
        Some(json!({
            "target_doctor_id": target_doctor_id,
            "target_provider_id": provider_id,
            "relationship_type": "referral",
            "description": "Approach target doctor for complex cases",
            "is_active": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, target_relationships_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}/doctors/{target_doctor_id}/relationships"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let target_relationships = target_relationships_body
        .as_array()
        .expect("target doctor relationships array");
    assert!(
        target_relationships.iter().any(|row| {
            row["target_doctor_id"] == doctor_id.to_string()
                && row["target_provider_id"] == provider_id.to_string()
                && row["relationship_type"] == "referral"
        }),
        "doctor relationships must be reciprocal"
    );

    let long_relationship_notes = "x".repeat(2001);
    let (status, relationship_notes_error) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/doctors/{doctor_id}/relationships"),
        &pm_bearer,
        Some(json!({
            "target_doctor_id": target_doctor_id,
            "target_provider_id": provider_id,
            "relationship_type": "professional",
            "notes": long_relationship_notes,
            "is_active": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        relationship_notes_error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("notes are too long")
    );

    let (status, fixed_service_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/services"),
        &pm_bearer,
        Some(json!({
            "service_name": "Fixed-price medical service",
            "description": "Allowed fixed price for medical providers",
            "price_type": "fixed",
            "price": 300.0,
            "currency": "EUR",
            "valid_from": "2026-02-01",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let fixed_service_id = Uuid::parse_str(fixed_service_body["id"].as_str().unwrap()).unwrap();

    let (status, service_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/services"),
        &pm_bearer,
        Some(json!({
            "service_name": "Echocardiography",
            "description": "Resting echo with reporting",
            "price_type": "range",
            "price_from": 300.0,
            "price_to": 420.0,
            "currency": "EUR",
            "valid_from": "2026-02-01",
            "valid_to": "2026-12-31",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let service_id = Uuid::parse_str(service_body["id"].as_str().unwrap()).unwrap();

    let (status, role_list) = json_request(
        &app,
        "GET",
        "/api/v1/providers/staff-roles?include_inactive=true",
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        role_list
            .as_array()
            .expect("staff role list")
            .iter()
            .any(|row| row["code"] == "secretary")
    );

    let managed_role_code = format!("managed_{}", tag.replace('-', "_"));
    let (status, role_body) = json_request(
        &app,
        "POST",
        "/api/v1/providers/staff-roles",
        &pm_bearer,
        Some(json!({
            "code": managed_role_code,
            "name_en": format!("Managed role {tag}"),
            "name_de": format!("Verwaltete Rolle {tag}"),
            "name_ru": format!("Managed role RU {tag}"),
            "sort_order": 15,
            "is_active": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let managed_role_id = Uuid::parse_str(role_body["id"].as_str().unwrap()).unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/staff-roles/{managed_role_id}/update"),
        &pm_bearer,
        Some(json!({
            "name_en": format!("Managed role updated {tag}"),
            "name_de": format!("Verwaltete Rolle aktualisiert {tag}"),
            "name_ru": format!("Managed role RU updated {tag}"),
            "sort_order": 16,
            "is_active": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/staff-roles/{managed_role_id}/deactivate"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, active_roles) = json_request(
        &app,
        "GET",
        "/api/v1/providers/staff-roles",
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !active_roles
            .as_array()
            .expect("active staff role list")
            .iter()
            .any(|row| row["code"] == managed_role_code)
    );

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/staff-roles/{managed_role_id}/activate"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, staff_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/staff"),
        &pm_bearer,
        Some(json!({
            "first_name": "Marta",
            "last_name": format!("Secretary {tag}"),
            "display_name": format!("Marta Secretary {tag}"),
            "role": managed_role_code,
            "department": "front desk",
            "gender": "female",
            "opening_hours": "Mon-Fri 08:00-18:00",
            "status": "active",
            "contacts": [
                {
                    "contact_kind": "phone",
                    "contact_type": "work",
                    "value": "+49 30 7778899",
                    "is_primary": true
                },
                {
                    "contact_kind": "email",
                    "contact_type": "work",
                    "value": format!("sec-{}@clinic-api.example", &tag[tag.len() - 12..]),
                    "is_primary": true
                }
            ],
            "notes": "Clinic coordinator",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let staff_id = Uuid::parse_str(staff_body["id"].as_str().unwrap()).unwrap();

    // Round-trip the entire payload through GET /providers/{id}.
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["id"], provider_id.to_string());
    assert_eq!(detail["name"], format!("Clinic API {tag}"));
    assert_eq!(detail["provider_type"], "medical");
    assert_eq!(detail["legal_name"], format!("Clinic API {tag} GmbH"));
    assert_eq!(detail["tax_id"], format!("DE-TAX-{tag}"));
    assert_eq!(detail["address_street"], "Hauptstr. 1");
    assert_eq!(detail["address_city"], "Berlin");
    assert_eq!(detail["address_zip"], "10115");
    assert_eq!(detail["address_country"], "Germany");
    assert_eq!(detail["phone"], "+49 30 1112233");
    assert_eq!(detail["email"], format!("info-{tag}@clinic-api.example"));
    let provider_contacts = detail["contacts"]
        .as_array()
        .expect("provider contacts array");
    assert!(provider_contacts.iter().any(|row| {
        row["contact_kind"] == "phone"
            && row["label"] == "Reception"
            && row["department"] == "front desk"
    }));
    assert!(provider_contacts.iter().any(|row| {
        row["contact_kind"] == "email"
            && row["contact_type"] == "department"
            && row["value"] == format!("info-{tag}@clinic-api.example")
    }));
    assert_eq!(detail["website"], "https://clinic-api.example");
    assert_eq!(detail["opening_hours"], "Mo-Fr 08:00-17:00");
    assert_eq!(detail["fachbereich"], "Cardiology");
    assert_eq!(detail["organization_level"], "organization");
    assert_eq!(detail["notes"], "Created via PM happy-path round-trip test");
    assert_eq!(detail["kooperationsvertrag"], kooperationsvertrag);
    let provider_specializations = detail["specializations"]
        .as_array()
        .expect("provider specializations array");
    assert!(
        provider_specializations
            .iter()
            .any(|row| row["name_en"] == "Cardiology")
    );
    assert!(
        provider_specializations
            .iter()
            .any(|row| row["name_en"] == "Neurology")
    );

    let doctors = detail["doctors"].as_array().expect("doctors array");
    let doctor_row = doctors
        .iter()
        .find(|row| row["id"] == doctor_id.to_string())
        .expect("created doctor visible in provider detail");
    assert_eq!(doctor_row["name"], format!("Dr Roundtrip {tag}"));
    assert_eq!(doctor_row["first_name"], "Roundtrip");
    assert_eq!(doctor_row["last_name"], tag);
    assert_eq!(doctor_row["title"], "Prof.");
    assert_eq!(doctor_row["role_code"], "chefarzt");
    assert_eq!(doctor_row["gender"], "female");
    assert_eq!(doctor_row["opening_hours"], "Mon-Fri 09:00-16:00");
    assert_eq!(doctor_row["fachbereich"], "Cardiology");
    let doctor_specializations = doctor_row["specializations"]
        .as_array()
        .expect("doctor specializations array");
    assert!(
        doctor_specializations
            .iter()
            .any(|row| row["name_en"] == "Internal medicine")
    );
    let doctor_contacts = doctor_row["contacts"]
        .as_array()
        .expect("doctor contacts array");
    assert!(
        doctor_contacts
            .iter()
            .any(|row| row["contact_kind"] == "phone" && row["contact_type"] == "private")
    );
    assert_eq!(doctor_row["license_number"], format!("LIC-{tag}"));
    assert_eq!(doctor_row["licensing_country"], "DE");
    assert_eq!(doctor_row["licensing_valid_until"], "2028-06-30");
    let relationships = doctor_row["relationships"]
        .as_array()
        .expect("doctor relationships array");
    assert!(relationships.iter().any(|row| {
        row["target_doctor_id"] == target_doctor_id.to_string()
            && row["target_provider_id"] == provider_id.to_string()
            && row["relationship_type"] == "referral"
    }));
    let langs = doctor_row["languages"].as_array().expect("languages array");
    assert!(langs.iter().any(|l| l == "de"));
    assert!(langs.iter().any(|l| l == "en"));
    assert!(langs.iter().any(|l| l == "uk"));

    let services = detail["services"].as_array().expect("services array");
    let fixed_service_row = services
        .iter()
        .find(|row| row["id"] == fixed_service_id.to_string())
        .expect("created fixed-price service visible in provider detail");
    assert_eq!(
        fixed_service_row["service_name"],
        "Fixed-price medical service"
    );
    assert_eq!(fixed_service_row["price_type"], "fixed");
    assert!(fixed_service_row["price"].to_string().contains("300"));

    let service_row = services
        .iter()
        .find(|row| row["id"] == service_id.to_string())
        .expect("created service visible in provider detail");
    assert_eq!(service_row["service_name"], "Echocardiography");
    assert_eq!(service_row["description"], "Resting echo with reporting");
    assert_eq!(service_row["price_type"], "range");
    assert!(service_row["price_from"].to_string().contains("300"));
    assert!(service_row["price_to"].to_string().contains("420"));
    assert_eq!(service_row["currency"], "EUR");
    assert_eq!(service_row["valid_from"], "2026-02-01");
    assert_eq!(service_row["valid_to"], "2026-12-31");

    let staff = detail["staff"].as_array().expect("staff array");
    let staff_row = staff
        .iter()
        .find(|row| row["id"] == staff_id.to_string())
        .expect("created staff visible in provider detail");
    assert_eq!(staff_row["display_name"], format!("Marta Secretary {tag}"));
    assert_eq!(staff_row["role"], managed_role_code);
    assert_eq!(staff_row["department"], "front desk");
    assert_eq!(staff_row["gender"], "female");
    assert_eq!(staff_row["opening_hours"], "Mon-Fri 08:00-18:00");
    let staff_contacts = staff_row["contacts"]
        .as_array()
        .expect("staff contacts array");
    assert!(
        staff_contacts
            .iter()
            .any(|row| row["contact_kind"] == "email" && row["contact_type"] == "work")
    );

    // Suppress the pool-only `admin_id` unused-warning if tests later evolve.
    let _ = admin_id;
}

#[tokio::test]
async fn create_provider_rejects_invalid_name_and_provider_type() {
    let Some((app, pool, _admin_id, bearer)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-create-validation");
    let _ = (&pool, tag.as_str());

    // Missing/empty name.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/providers",
        &bearer,
        Some(json!({
            "name": "   ",
            "provider_type": "medical",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("name")
    );

    // Invalid provider_type enum.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/providers",
        &bearer,
        Some(json!({
            "name": "Clinic Invalid Type",
            "provider_type": "hospital",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("medical")
    );
}

#[tokio::test]
async fn non_medical_provider_rejects_provider_specializations() {
    let Some((app, _pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-nonmedical-specs");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/providers",
        &bearer,
        Some(json!({
            "name": format!("Travel Direct Specs {tag}"),
            "provider_type": "non_medical",
            "specializations": ["Cardiology"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("specializations")
    );

    let (status, create_body) = json_request(
        &app,
        "POST",
        "/api/v1/providers",
        &bearer,
        Some(json!({
            "name": format!("Travel Clean {tag}"),
            "provider_type": "non_medical",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let non_medical_id = Uuid::parse_str(create_body["id"].as_str().unwrap()).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{non_medical_id}/doctors"),
        &bearer,
        Some(json!({
            "first_name": "Travel",
            "last_name": "Contact",
            "title": "PD",
            "specializations": ["Cardiology"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("specializations")
    );

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{non_medical_id}/update"),
        &bearer,
        Some(json!({
            "name": format!("Travel Clean Updated {tag}"),
            "provider_type": "non_medical",
            "specializations": ["Neurology"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("specializations")
    );

    let (status, medical_body) = json_request(
        &app,
        "POST",
        "/api/v1/providers",
        &bearer,
        Some(json!({
            "name": format!("Clinic Convert {tag}"),
            "provider_type": "medical",
            "specializations": ["Cardiology"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let medical_id = Uuid::parse_str(medical_body["id"].as_str().unwrap()).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{medical_id}/doctors"),
        &bearer,
        Some(json!({
            "first_name": "Invalid",
            "last_name": "Title",
            "title": "Frau Dr. med.",
            "gender": "female",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("titel")
    );

    let (status, doctor_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{medical_id}/doctors"),
        &bearer,
        Some(json!({
            "first_name": "Valid",
            "last_name": "Doctor",
            "title": "Dr. med.",
            "specializations": ["Cardiology"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let doctor_id = Uuid::parse_str(doctor_body["id"].as_str().unwrap()).unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{medical_id}/update"),
        &bearer,
        Some(json!({
            "name": format!("Clinic Converted {tag}"),
            "provider_type": "non_medical",
            "specializations": [],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{medical_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["provider_type"], "non_medical");
    assert_eq!(detail["specializations"].as_array().unwrap().len(), 0);
    let doctors = detail["doctors"].as_array().expect("doctors array");
    let doctor = doctors
        .iter()
        .find(|row| row["id"] == doctor_id.to_string())
        .expect("doctor remains visible after provider conversion");
    assert_eq!(doctor["specializations"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn create_provider_is_forbidden_for_operational_non_admin_roles() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-create-rbac");
    let payload = json!({
        "name": format!("Clinic Forbidden {tag}"),
        "provider_type": "medical",
    });

    for role in [
        "billing",
        "sales",
        "concierge",
        "interpreter",
        "teamlead_interpreter",
        "it_admin",
    ] {
        let user_id = seed_user(&pool, &format!("{tag}-{role}"), role).await;
        let bearer = auth_header_for(user_id, role);
        let (status, _) = json_request(
            &app,
            "POST",
            "/api/v1/providers",
            &bearer,
            Some(payload.clone()),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "expected {role} to be forbidden from POST /providers"
        );
    }

    let ceo_bearer = auth_header_for(admin_id, "ceo");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/providers",
        &ceo_bearer,
        Some(json!({
            "name": format!("Clinic CEO {tag}"),
            "provider_type": "medical",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(body["id"].as_str().is_some());
}

#[tokio::test]
async fn create_doctor_and_service_validate_required_fields_and_date_windows() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-doctor-service-validation");
    let provider_id = seed_provider(&pool, &tag).await;
    let _ = admin_id;

    // Doctor: empty name.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/doctors"),
        &bearer,
        Some(json!({ "name": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("name")
    );

    // Doctor: invalid licensing_valid_until format.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/doctors"),
        &bearer,
        Some(json!({
            "name": "Dr Bad Date",
            "licensing_valid_until": "31-12-2027",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("date")
    );

    // Service: negative price.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/services"),
        &bearer,
        Some(json!({
            "service_name": "Negative price",
            "price": -50.0,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("price")
    );

    // Service: valid_to before valid_from.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/services"),
        &bearer,
        Some(json!({
            "service_name": "Inverted window",
            "price": 100.0,
            "valid_from": "2026-06-01",
            "valid_to": "2026-05-01",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("valid_to")
    );
}

#[tokio::test]
async fn billing_can_read_kooperationsvertrag_jsonb_via_provider_detail() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-billing-koop");
    let provider_id = seed_provider(&pool, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");

    let kooperationsvertrag = json!({
        "valid_from": "2026-01-01",
        "discount_pct": 7.0,
        "payment_terms_days": 14,
        "billing_contact": format!("billing-{tag}@clinic.example"),
        "internal_notes": "Confidential billing terms",
    });

    sqlx::query("UPDATE providers SET kooperationsvertrag = $2 WHERE id = $1")
        .bind(provider_id)
        .bind(&kooperationsvertrag)
        .execute(&pool)
        .await
        .unwrap();

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["id"], provider_id.to_string());
    assert_eq!(detail["kooperationsvertrag"], kooperationsvertrag);

    // The list endpoint must also surface `has_contract = true` once the JSONB is populated,
    // so Billing dashboards can filter for clinics with active cooperation terms.
    let (status, list) = json_request(
        &app,
        "GET",
        "/api/v1/providers?has_contract=true",
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = list
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == provider_id.to_string())
        .expect("provider with kooperationsvertrag should be visible to billing");
    assert_eq!(row["has_contract"], true);
}

#[tokio::test]
async fn providers_list_supports_provider_level_fachbereich_city_and_contract_filters() {
    let Some((app, pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-extra-filters");

    // Three providers: two medical (one cardio + Berlin + contract, one neuro + Munich + no
    // contract) and one non-medical decoy that should never match.
    let cardio_id =
        seed_provider_with_type(&pool, &format!("{tag}-cardio"), "medical", "Germany").await;
    let neuro_id =
        seed_provider_with_type(&pool, &format!("{tag}-neuro"), "medical", "Germany").await;
    let _decoy_non_medical =
        seed_provider_with_type(&pool, &format!("{tag}-decoy"), "non_medical", "Germany").await;

    sqlx::query(
        r#"UPDATE providers
           SET fachbereich = $2,
               address_city = $3,
               kooperationsvertrag = $4
           WHERE id = $1"#,
    )
    .bind(cardio_id)
    .bind("Cardiology")
    .bind("Berlin")
    .bind(json!({"valid_from": "2026-01-01"}))
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        r#"UPDATE providers
           SET fachbereich = $2,
               address_city = $3,
               kooperationsvertrag = NULL
           WHERE id = $1"#,
    )
    .bind(neuro_id)
    .bind("Neurology")
    .bind("Munich")
    .execute(&pool)
    .await
    .unwrap();

    // Provider-level Fachbereich filter (distinct from doctor_fachbereich already covered).
    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/providers?fachbereich=Cardiology",
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(
        items.iter().any(|row| row["id"] == cardio_id.to_string()),
        "Cardiology fachbereich filter must include cardio provider"
    );
    assert!(
        !items.iter().any(|row| row["id"] == neuro_id.to_string()),
        "Cardiology fachbereich filter must exclude neuro provider"
    );

    // City filter — provider-level address_city.
    let (status, body) =
        json_request(&app, "GET", "/api/v1/providers?city=Munich", &bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.iter().any(|row| row["id"] == neuro_id.to_string()));
    assert!(!items.iter().any(|row| row["id"] == cardio_id.to_string()));

    // has_contract=true → only cardio_id (which has kooperationsvertrag JSONB).
    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/providers?has_contract=true",
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.iter().any(|row| row["id"] == cardio_id.to_string()));
    assert!(!items.iter().any(|row| row["id"] == neuro_id.to_string()));

    // has_contract=false → only neuro_id.
    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/providers?has_contract=false",
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.iter().any(|row| row["id"] == neuro_id.to_string()));
    assert!(!items.iter().any(|row| row["id"] == cardio_id.to_string()));
}

#[tokio::test]
async fn providers_list_supports_minimum_rating_filter() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-rating-filter");
    let high_rated_id =
        seed_provider_with_type(&pool, &format!("{tag}-high"), "medical", "Germany").await;
    let low_rated_id =
        seed_provider_with_type(&pool, &format!("{tag}-low"), "medical", "Germany").await;
    let patient_a = seed_patient(&pool, admin_id, &format!("{tag}-patient-a")).await;
    let patient_b = seed_patient(&pool, admin_id, &format!("{tag}-patient-b")).await;
    let patient_c = seed_patient(&pool, admin_id, &format!("{tag}-patient-c")).await;

    sqlx::query(
        r#"INSERT INTO patient_feedback_forms (
                patient_id, provider_id, submitted_by, source, overall_score, nps_score
           ) VALUES
                ($1, $2, $3, 'staff_capture', 5, 10),
                ($4, $2, $3, 'staff_capture', 4, 9),
                ($5, $6, $3, 'staff_capture', 3, 6)"#,
    )
    .bind(patient_a)
    .bind(high_rated_id)
    .bind(admin_id)
    .bind(patient_b)
    .bind(patient_c)
    .bind(low_rated_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) =
        json_request(&app, "GET", "/api/v1/providers?rating_gte=4", &bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|row| row["id"] == high_rated_id.to_string())
    );
    assert!(
        !items
            .iter()
            .any(|row| row["id"] == low_rated_id.to_string())
    );

    let high_rated = items
        .iter()
        .find(|row| row["id"] == high_rated_id.to_string())
        .expect("high-rated provider must stay visible");
    assert_eq!(high_rated["rating_count"], 2);
    let avg_rating = high_rated["avg_rating"]
        .as_f64()
        .expect("avg_rating must be numeric");
    assert!(
        (avg_rating - 4.5).abs() < 0.01,
        "expected avg_rating 4.5, got {avg_rating}"
    );
}

// --- EPIC 1: Patientenakte ------------------------------------------------------------------
// Closes Excel rows 1, 2, 3 and 5 for the patient registry. The existing suite seeds patients
// via a raw SQL helper and only round-trips a minimal subset of fields; these tests cement
// `POST /patients` validation, a full 22-field round-trip, the `P-YYYYMMDD-NNNN` sequence
// format, the 4 anamnese sub-endpoints that were never exercised (`vorerkrankungen`,
// `allergien`, `impfstatus`, `pain`), the timeline filters Excel row 3 requires, and the CEO
// Vollzugriff + audit-log rule from row 5.

#[tokio::test]
async fn create_patient_rejects_missing_and_invalid_required_fields() {
    let Some((app, _pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let base = json!({
        "first_name": "Ada",
        "last_name": "Lovelace",
        "birth_date": "1990-01-01",
        "gender": "female",
    });

    let mut missing_first = base.clone();
    missing_first["first_name"] = json!("");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(missing_first),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("first name")
    );

    let mut whitespace_first = base.clone();
    whitespace_first["first_name"] = json!("   ");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(whitespace_first),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("first name")
    );

    let mut missing_last = base.clone();
    missing_last["last_name"] = json!("");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(missing_last),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("last name")
    );

    let mut whitespace_last = base.clone();
    whitespace_last["last_name"] = json!("   ");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(whitespace_last),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("last name")
    );

    let mut missing_birth = base.clone();
    missing_birth["birth_date"] = json!("");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(missing_birth),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("birth")
    );

    let mut invalid_birth = base.clone();
    invalid_birth["birth_date"] = json!("not-a-date");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(invalid_birth),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("birth_date format")
    );

    let mut minor_without_guardian = base.clone();
    minor_without_guardian["birth_date"] = json!("2020-01-01");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(minor_without_guardian),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("guardian")
    );

    let mut bad_gender = base.clone();
    bad_gender["gender"] = json!("unspecified");
    let (status, body) =
        json_request(&app, "POST", "/api/v1/patients", &bearer, Some(bad_gender)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("gender")
    );

    let mut bad_insurance = base.clone();
    bad_insurance["insurance_type"] = json!("corporate");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(bad_insurance),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("insurance type")
    );
}

#[tokio::test]
async fn create_and_update_patient_reject_noncanonical_select_fields() {
    let Some((app, _pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let base = json!({
        "first_name": "Ada",
        "last_name": "Lovelace",
        "birth_date": "1990-01-01",
        "gender": "female",
    });

    let mut invalid_nationality = base.clone();
    invalid_nationality["nationality"] = json!("Martian");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(invalid_nationality),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("nationality")
    );

    let mut invalid_country = base.clone();
    invalid_country["address_country"] = json!("Atlantis");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(invalid_country),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("address_country")
    );

    let mut invalid_language = base.clone();
    invalid_language["languages"] = json!(["de", "xx"]);
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(invalid_language),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("language")
    );

    let (status, create_body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &bearer,
        Some(json!({
            "first_name": "Valid",
            "last_name": "Selects",
            "birth_date": "1990-01-01",
            "gender": "female",
            "nationality": "Ukrainian",
            "residence_country": "Germany",
            "address_country": "Germany",
            "languages": ["de", "uz"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let patient_id = Uuid::parse_str(create_body["id"].as_str().unwrap()).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &bearer,
        Some(json!({
            "residence_country": "Neverland",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("residence_country")
    );

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &bearer,
        Some(json!({
            "languages": ["de", "zz"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("language")
    );
}

#[tokio::test]
async fn create_patient_accepts_minor_with_guardian_relation() {
    let Some((app, _pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-minor-guardian");
    let payload = json!({
        "first_name": "Minor",
        "last_name": format!("Patient {tag}"),
        "birth_date": "2020-01-01",
        "gender": "female",
        "patient_relations": [
            {
                "related_name": "Guardian Person",
                "relation_type": "guardian",
                "is_emergency_contact": true,
                "phone": "+49 30 123456"
            }
        ]
    });

    let (status, create_body) =
        json_request(&app, "POST", "/api/v1/patients", &bearer, Some(payload)).await;
    assert_eq!(status, StatusCode::CREATED);
    let patient_id = Uuid::parse_str(create_body["id"].as_str().unwrap()).unwrap();

    let (status, relations) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/relations"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let relations = relations.as_array().expect("relations array");
    assert_eq!(relations.len(), 1);
    assert_eq!(relations[0]["relation_type"], "guardian");
    assert_eq!(relations[0]["related_name"], "Guardian Person");
    assert_eq!(relations[0]["is_emergency_contact"], true);
}

#[tokio::test]
async fn pm_can_create_patient_with_full_payload_and_round_trip_via_get_patient() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-full-payload");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let payload = json!({
        "title": "Dr.",
        "first_name": format!("First {tag}"),
        "last_name": format!("Last {tag}"),
        "birth_date": "1985-06-15",
        "gender": "female",
        "nationality": "Ukrainian",
        "residence_country": "Germany",
        "languages": ["de", "en", "uk"],
        "phone_primary": "+49 30 1112233",
        "phone_secondary": "+380 44 0000000",
        "email": format!("{tag}@example.com"),
        "address_street": "Hauptstr. 42",
        "address_city": "Berlin",
        "address_zip": "10115",
        "address_country": "Germany",
        "insurance_provider": "Techniker Krankenkasse",
        "insurance_number": format!("TK-{tag}"),
        "insurance_type": "public",
        "emergency_contact_name": "Emergency Contact",
        "emergency_contact_phone": "+49 30 4445566",
        "emergency_contact_relation": "spouse",
        "notes": "Full payload round-trip",
    });

    let (status, create_body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &pm_bearer,
        Some(payload.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let patient_id = Uuid::parse_str(create_body["id"].as_str().unwrap()).unwrap();
    let returned_patient_id = create_body["patient_id"]
        .as_str()
        .expect("patient_id returned on create")
        .to_string();
    assert!(
        returned_patient_id.starts_with("P-"),
        "patient_id must follow P-YYYYMMDD-NNNN format, got {returned_patient_id}"
    );

    // The create handler does not auto-assign the PM — the PM needs an explicit assignment to
    // read the record back. Seed one and then GET the full detail.
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["id"], patient_id.to_string());
    assert_eq!(detail["patient_id"], returned_patient_id);
    assert_eq!(detail["title"], "Dr.");
    assert_eq!(detail["first_name"], format!("First {tag}"));
    assert_eq!(detail["last_name"], format!("Last {tag}"));
    assert_eq!(detail["birth_date"], "1985-06-15");
    assert_eq!(detail["gender"], "female");
    assert_eq!(detail["nationality"], "Ukrainian");
    assert_eq!(detail["residence_country"], "Germany");
    let langs = detail["languages"].as_array().expect("languages array");
    assert!(langs.iter().any(|l| l == "de"));
    assert!(langs.iter().any(|l| l == "en"));
    assert!(langs.iter().any(|l| l == "uk"));
    assert_eq!(detail["phone_primary"], "+49 30 1112233");
    assert_eq!(detail["phone_secondary"], "+380 44 0000000");
    assert_eq!(detail["email"], format!("{tag}@example.com"));
    assert_eq!(detail["address_street"], "Hauptstr. 42");
    assert_eq!(detail["address_city"], "Berlin");
    assert_eq!(detail["address_zip"], "10115");
    assert_eq!(detail["address_country"], "Germany");
    assert_eq!(detail["insurance_provider"], "Techniker Krankenkasse");
    assert_eq!(detail["insurance_number"], format!("TK-{tag}"));
    assert_eq!(detail["insurance_type"], "public");
    assert_eq!(detail["emergency_contact_name"], "Emergency Contact");
    assert_eq!(detail["emergency_contact_phone"], "+49 30 4445566");
    assert_eq!(detail["emergency_contact_relation"], "spouse");
    assert_eq!(detail["notes"], "Full payload round-trip");
}

#[tokio::test]
async fn patient_id_sequence_generates_unique_human_readable_codes() {
    let Some((app, _pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-id-seq");
    let mut seen = Vec::new();
    for idx in 0..3 {
        let (status, body) = json_request(
            &app,
            "POST",
            "/api/v1/patients",
            &bearer,
            Some(json!({
                "first_name": format!("Seq {tag}-{idx}"),
                "last_name": "Tester",
                "birth_date": "1992-03-14",
                "gender": "diverse",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let code = body["patient_id"]
            .as_str()
            .expect("patient_id present")
            .to_string();

        // Format: P-YYYYMMDD-NNNN
        let parts: Vec<&str> = code.split('-').collect();
        assert_eq!(parts.len(), 3, "unexpected patient_id format: {code}");
        assert_eq!(parts[0], "P");
        assert_eq!(parts[1].len(), 8, "date segment must be YYYYMMDD: {code}");
        assert!(
            parts[1].chars().all(|c| c.is_ascii_digit()),
            "date segment must be numeric: {code}"
        );
        assert_eq!(
            parts[2].len(),
            4,
            "sequence segment must be zero-padded 4: {code}"
        );
        assert!(
            parts[2].chars().all(|c| c.is_ascii_digit()),
            "sequence segment must be numeric: {code}"
        );

        assert!(
            !seen.contains(&code),
            "patient_id sequence must be unique, got duplicate {code}"
        );
        seen.push(code);
    }
    assert_eq!(seen.len(), 3);
}

#[tokio::test]
async fn patient_diagnoses_section_round_trip_via_api() {
    let Some((app, pool, admin_id, ceo_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-vorerkrankungen");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/cases",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "hauptanfragegrund": "Pre-existing conditions intake",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/diagnoses"),
        &ceo_bearer,
        Some(json!({
            "items": [
                {
                    "case_id": case_id,
                    "kind": "secondary",
                    "label": "Hypertonie",
                    "diagnosed_on": "2020-05-01",
                    "note": "Dauermedikation seit 5 Jahren",
                },
                {
                    "case_id": case_id,
                    "kind": "secondary",
                    "label": "Typ-2-Diabetes",
                    "diagnosed_on": "2022-11-01",
                    "note": null,
                }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 2);

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/clinical"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = detail["diagnoses"].as_array().expect("diagnoses array");
    assert_eq!(items.len(), 2);
    let hypertension = items
        .iter()
        .find(|row| row["label"] == "Hypertonie")
        .expect("Hypertonie row present");
    assert_eq!(hypertension["diagnosed_on"], "2020-05-01");
    assert_eq!(hypertension["note"], "Dauermedikation seit 5 Jahren");
    let diabetes = items
        .iter()
        .find(|row| row["label"] == "Typ-2-Diabetes")
        .expect("Diabetes row present");
    assert_eq!(diabetes["diagnosed_on"], "2022-11-01");
}

#[tokio::test]
async fn patient_allergies_section_round_trip_via_api() {
    let Some((app, pool, admin_id, ceo_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-allergien");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/clinical-warnings"),
        &ceo_bearer,
        Some(json!({
            "kind": "allergie",
            "items": [
                {
                    "label": "Penicillin",
                    "reaction": "Hautausschlag und Atemnot innerhalb 30 Minuten",
                },
                {
                    "label": "Latex",
                    "reaction": "Hautrötung beim Kontakt",
                }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 2);

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/clinical"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = detail["allergien"].as_array().expect("allergien array");
    assert_eq!(items.len(), 2);
    let penicillin = items
        .iter()
        .find(|row| row["label"] == "Penicillin")
        .expect("Penicillin row present");
    assert_eq!(
        penicillin["reaction"],
        "Hautausschlag und Atemnot innerhalb 30 Minuten"
    );
    assert!(items.iter().any(|row| row["label"] == "Latex"));
}

#[tokio::test]
async fn patient_impfstatus_section_round_trip_via_api() {
    let Some((app, pool, admin_id, ceo_bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-impfstatus");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let status_text = "Tetanus 2023, Grippe 2024, MMR vollständig";
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/impfstatus"),
        &ceo_bearer,
        Some(json!({ "status_text": status_text })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/impfstatus"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["impfstatus"]["status_text"], status_text);
}

#[tokio::test]
async fn case_pain_records_section_round_trip_with_all_twelve_fields_via_api() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-pain");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/cases",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "hauptanfragegrund": "Chronic back pain assessment",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();

    // Cement the entire 12-field pain block exactly as described in the Anamnese PDF.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/{case_id}/pain"),
        &pm_bearer,
        Some(json!({
            "items": [{
                "lokalisierung": "Lower back, right side",
                "seit_wann": "ca. 6 months ago",
                "ursache": "Heavy lifting at work, no trauma",
                "qualitaet": "ziehend, stechend bei Bewegung",
                "kontinuitaet": "bei Belastung und langem Stehen",
                "entwicklung": "zunehmend in letzten 4 Wochen",
                "nrs_aktuell": 7,
                "nrs_anfang": 4,
                "dauer_anfang": "wenige Minuten",
                "dauer_aktuell": "bis zu 2 Stunden nach Belastung",
                "ausstrahlung": "ins rechte Bein bis zum Knie",
                "auftreten": "schleichend"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/cases/{case_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pains = detail["pain_records"]
        .as_array()
        .expect("pain_records array");
    assert_eq!(pains.len(), 1);
    let pain = &pains[0];
    assert_eq!(pain["lokalisierung"], "Lower back, right side");
    assert_eq!(pain["seit_wann"], "ca. 6 months ago");
    assert_eq!(pain["ursache"], "Heavy lifting at work, no trauma");
    assert_eq!(pain["qualitaet"], "ziehend, stechend bei Bewegung");
    assert_eq!(pain["kontinuitaet"], "bei Belastung und langem Stehen");
    assert_eq!(pain["entwicklung"], "zunehmend in letzten 4 Wochen");
    assert_eq!(pain["nrs_aktuell"], 7);
    assert_eq!(pain["nrs_anfang"], 4);
    assert_eq!(pain["dauer_anfang"], "wenige Minuten");
    assert_eq!(pain["dauer_aktuell"], "bis zu 2 Stunden nach Belastung");
    assert_eq!(pain["ausstrahlung"], "ins rechte Bein bis zum Knie");
    assert_eq!(pain["auftreten"], "schleichend");
}

#[tokio::test]
async fn patient_owned_pain_and_symptoms_do_not_require_a_case() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-owned-pain-symptoms");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/pain"),
        &pm_bearer,
        Some(json!({
            "items": [{
                "lokalisierung": "Right shoulder",
                "nrs_aktuell": 6,
                "nrs_anfang": 3
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"], 1);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/symptoms"),
        &pm_bearer,
        Some(json!({
            "items": [{
                "beschreibung": "Intermittent numbness",
                "fachrichtung": "Neurology"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"], 1);

    let (status, pain) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/pain"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{pain}");
    assert_eq!(pain["items"][0]["lokalisierung"], "Right shoulder");
    assert!(pain["items"][0]["case_id"].is_null());

    let (status, symptoms) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/symptoms"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{symptoms}");
    assert_eq!(
        symptoms["items"][0]["beschreibung"],
        "Intermittent numbness"
    );
    assert!(symptoms["items"][0]["case_id"].is_null());

    let pain_owner: (Uuid, Option<Uuid>) =
        sqlx::query_as("SELECT patient_id, case_id FROM pain_records WHERE patient_id = $1")
            .bind(patient_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(pain_owner, (patient_id, None));

    let symptom_owner: (Uuid, Option<Uuid>) =
        sqlx::query_as("SELECT patient_id, case_id FROM symptome WHERE patient_id = $1")
            .bind(patient_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(symptom_owner, (patient_id, None));

    let sections: Vec<String> = sqlx::query_scalar(
        "SELECT section FROM patient_clinical_versions
         WHERE patient_id = $1 AND section IN ('pain_records', 'symptoms')
         ORDER BY section",
    )
    .bind(patient_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(sections, vec!["pain_records", "symptoms"]);

    let unrelated_pm_id = seed_user(&pool, &unique_tag("unrelated-pm"), "patient_manager").await;
    let unrelated_bearer = auth_header_for(unrelated_pm_id, "patient_manager");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/pain"),
        &unrelated_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn case_text_snippets_support_create_list_update() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-text-snippets");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/cases/text-snippets",
        &pm_bearer,
        Some(json!({
            "label": "Initialer Verlauf",
            "category": "anamnese",
            "body": "Patient {patient_name} berichtet über {hauptanfragegrund}.",
            "is_active": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let snippet_id = created["id"].as_str().unwrap();

    let (status, list_body) =
        json_request(&app, "GET", "/api/v1/cases/text-snippets", &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let snippets = list_body.as_array().unwrap();
    let snippet = snippets
        .iter()
        .find(|item| item["id"] == snippet_id)
        .expect("created snippet present");
    assert_eq!(snippet["label"], "Initialer Verlauf");
    assert_eq!(snippet["category"], "anamnese");
    assert_eq!(
        snippet["body"],
        "Patient {patient_name} berichtet über {hauptanfragegrund}."
    );
    assert_eq!(snippet["is_active"], true);

    let (status, updated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/cases/text-snippets/{snippet_id}/update"),
        &pm_bearer,
        Some(json!({
            "label": "Follow-up Verlauf",
            "category": "followup",
            "body": "Kontrolle am {today} für {patient_name}.",
            "is_active": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["label"], "Follow-up Verlauf");
    assert_eq!(updated["is_active"], false);

    let (status, list_body) =
        json_request(&app, "GET", "/api/v1/cases/text-snippets", &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let snippets = list_body.as_array().unwrap();
    let snippet = snippets
        .iter()
        .find(|item| item["id"] == snippet_id)
        .expect("updated snippet present");
    assert_eq!(snippet["label"], "Follow-up Verlauf");
    assert_eq!(snippet["category"], "followup");
    assert_eq!(snippet["body"], "Kontrolle am {today} für {patient_name}.");
    assert_eq!(snippet["is_active"], false);
}

#[tokio::test]
async fn interpreter_cannot_manage_case_text_snippets() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("case-text-snippets-rbac");
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    let (status, _) = json_request(
        &app,
        "GET",
        "/api/v1/cases/text-snippets",
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "POST",
        "/api/v1/cases/text-snippets",
        &interpreter_bearer,
        Some(json!({
            "label": "Forbidden",
            "category": "anamnese",
            "body": "Should not be created",
            "is_active": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn patient_timeline_supports_entity_type_category_source_and_range_filters() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("timeline-filters");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    seed_appointment(
        &pool,
        patient_id,
        provider_id,
        doctor_id,
        admin_id,
        &format!("Timeline {tag} consult"),
        "confirmed",
        "2026-04-18",
    )
    .await;

    // Seed an old appointment that must fall out of the 30d range.
    sqlx::query(
        r#"INSERT INTO appointments (
                patient_id, provider_id, doctor_id, title, status, date, appointment_type,
                created_by
           ) VALUES ($1, $2, $3, $4, 'confirmed', $5, 'medical', $6)"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(format!("Ancient {tag}"))
    .bind(chrono::NaiveDate::from_ymd_opt(2024, 1, 5).unwrap())
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    seed_case(
        &pool,
        patient_id,
        admin_id,
        &format!("C-{tag}"),
        "open",
        &format!("Timeline case {tag}"),
    )
    .await;

    // Plain read with no filters must surface both categories.
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline?limit=50"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().expect("items array");
    assert!(
        items
            .iter()
            .any(|item| item["entity_type"] == "appointment")
    );
    assert!(items.iter().any(|item| item["entity_type"] == "case"));
    assert_eq!(body["summary"]["total"], body["total"]);
    let entity_counts = body["summary"]["entity_counts"]
        .as_array()
        .expect("timeline entity facets");
    assert!(
        entity_counts
            .iter()
            .any(|entry| entry["entity_type"] == "appointment")
    );
    assert!(
        entity_counts
            .iter()
            .any(|entry| entry["entity_type"] == "case")
    );
    let category_facets = body["facets"]["categories"]
        .as_array()
        .expect("timeline category facets");
    assert!(
        category_facets
            .iter()
            .any(|entry| entry["value"] == "medical")
    );

    // entity_type filter — only appointments remain.
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline?entity_type=appointment"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert!(!items.is_empty());
    assert!(
        items
            .iter()
            .all(|item| item["entity_type"] == "appointment")
    );
    assert!(
        body["summary"]["entity_counts"]
            .as_array()
            .expect("entity facets ignore their own filter")
            .iter()
            .any(|entry| entry["entity_type"] == "case"),
        "entity facets must remain navigable while an entity filter is active"
    );

    // category filter (appointment category = medical) still yields rows.
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline?entity_type=appointment&category=medical"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .all(|item| item["category"] == "medical" && item["entity_type"] == "appointment")
    );

    // range filter drops the 2024 appointment, only the 2026-04-18 slot survives 30d window.
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline?entity_type=appointment&range=30d"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .all(|item| item["title"] != format!("Ancient {tag}")),
        "range=30d must exclude the 2024 slot"
    );

    // Source (provider name) filter is an exact match against the concatenated
    // `"<Clinic> · <Doctor>"` source_label built by the timeline CTE.
    let source_label = format!("Clinic {tag} · Doctor {tag}");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!(
            "/api/v1/patients/{patient_id}/timeline?entity_type=appointment&source={}",
            urlencode(&source_label)
        ),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert!(
        !items.is_empty(),
        "source filter by exact clinic·doctor label must match seeded appointment"
    );
    assert!(
        items
            .iter()
            .all(|item| item["source_label"] == source_label)
    );

    // `search=` applies ILIKE fuzzy matching across title + source_label, so a clinic
    // substring still returns the row without forcing the exact full label.
    let clinic_substring = format!("Clinic {tag}");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!(
            "/api/v1/patients/{patient_id}/timeline?entity_type=appointment&search={}",
            urlencode(&clinic_substring)
        ),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert!(
        !items.is_empty(),
        "search filter by clinic substring must match seeded appointment"
    );

    // Invalid range returns 422 — cement the whitelist.
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline?range=forever"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

fn urlencode(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            ' ' => "%20".to_string(),
            c if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') => c.to_string(),
            c => {
                let mut buf = [0u8; 4];
                let bytes = c.encode_utf8(&mut buf).as_bytes();
                bytes.iter().map(|b| format!("%{b:02X}")).collect()
            }
        })
        .collect()
}

#[tokio::test]
async fn ceo_can_update_unassigned_patient_and_audit_log_records_the_mutation() {
    let Some((app, pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("ceo-update-audit");
    // Seed a brand-new admin so that CEO has zero assignment rows pointing at the patient.
    let patient_owner = seed_user(&pool, &format!("{tag}-other-admin"), "patient_manager").await;
    let patient_id = seed_patient(&pool, patient_owner, &tag).await;

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &bearer,
        Some(json!({
            "first_name": format!("CEO-Changed {tag}"),
            "last_name": "Updated",
            "birth_date": "2004-02-03",
            "gender": "diverse",
            "notes": "Updated by CEO without assignment",
            "legal_status": {
                "compliance_completed": true,
                "contract_status": "signed",
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Verify the mutation is visible through GET.
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["first_name"], format!("CEO-Changed {tag}"));
    assert_eq!(detail["birth_date"], "2004-02-03");
    assert_eq!(detail["gender"], "diverse");
    assert_eq!(detail["notes"], "Updated by CEO without assignment");

    // Audit log records the `update_patient` domain event with the caller as actor.
    support::wait_until("update_patient audit entry", || async {
        let exists: Option<Uuid> = sqlx::query_scalar(
            r#"SELECT entity_id
               FROM audit_log
               WHERE action = 'update_patient'
                 AND entity_type = 'patient'
                 AND entity_id = $1
               ORDER BY created_at DESC
               LIMIT 1"#,
        )
        .bind(patient_id)
        .fetch_optional(&pool)
        .await
        .unwrap();
        exists.is_some()
    })
    .await;

    let context: Value = sqlx::query_scalar(
        r#"SELECT context
           FROM audit_log
           WHERE action = 'update_patient'
             AND entity_type = 'patient'
             AND entity_id = $1
           ORDER BY created_at DESC
           LIMIT 1"#,
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(context["legal_status_updated"], true);
    assert_eq!(context["birth_date_updated"], true);
    assert_eq!(context["gender_updated"], true);
    assert_eq!(context["compliance_completed"], true);
    assert_eq!(context["contract_status"], "signed");
}

#[tokio::test]
async fn concierge_and_patient_manager_can_list_non_medical_providers() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("non-medical-list-roles");
    let non_medical_id =
        seed_provider_with_type(&pool, &format!("{tag}-travel"), "non_medical", "Austria").await;
    let medical_decoy_id =
        seed_provider_with_type(&pool, &format!("{tag}-clinic"), "medical", "Germany").await;

    let concierge_id = seed_user(&pool, &format!("{tag}-concierge"), "concierge").await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;

    for (role, user_id) in [("concierge", concierge_id), ("patient_manager", pm_id)] {
        let bearer = auth_header_for(user_id, role);
        let (status, body) = json_request(
            &app,
            "GET",
            "/api/v1/providers?provider_type=non_medical",
            &bearer,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{role} must be allowed to list non-medical providers"
        );
        let items = body.as_array().unwrap();
        assert!(
            items
                .iter()
                .any(|row| row["id"] == non_medical_id.to_string()),
            "{role} must see the seeded non-medical provider"
        );
        assert!(
            !items
                .iter()
                .any(|row| row["id"] == medical_decoy_id.to_string()),
            "{role} list with provider_type=non_medical must exclude medical providers"
        );
    }
}

async fn seed_order_line(
    pool: &PgPool,
    order_id: Uuid,
    provider_id: Option<Uuid>,
    service_key: Option<&str>,
    description: &str,
    notes: &str,
) -> Uuid {
    // The catalog snapshot trigger fills the service key from the linked
    // catalog service (and clears it on a line without one), so a keyed line
    // links the catalog entry.
    sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, vat_rate, provider_id,
                agency_service_id, notes
           ) VALUES (
                $1, $2, 1, 480, 19, $3,
                (SELECT id FROM agency_service_catalog WHERE service_key = $4), $5
           )
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(description)
    .bind(provider_id)
    .bind(service_key)
    .bind(notes)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn line_ids(body: &Value) -> Vec<String> {
    body["leistungen"]
        .as_array()
        .map(|lines| {
            lines
                .iter()
                .filter_map(|line| line["id"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn concierge_and_interpreter_team_lead_read_only_their_part_of_an_order() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("order-part-readers");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let clinic_id = seed_provider(&pool, &format!("{tag}-clinic")).await;
    let transfer_id =
        seed_provider_with_type(&pool, &format!("{tag}-transfer"), "non_medical", "Germany").await;
    let needs = format!("Knee replacement consult {tag}");
    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("ORD-PART-{tag}"),
        "execution",
        "active",
        &needs,
    )
    .await;
    let medical_line = seed_order_line(
        &pool,
        order_id,
        Some(clinic_id),
        None,
        &format!("Knee surgery {tag}"),
        "Implant size 7",
    )
    .await;
    let transfer_line = seed_order_line(
        &pool,
        order_id,
        Some(transfer_id),
        None,
        &format!("Airport transfer {tag}"),
        "Pick up at gate",
    )
    .await;
    let interpreter_line = seed_order_line(
        &pool,
        order_id,
        None,
        Some("interpreter_hours"),
        &format!("Interpreter hours {tag}"),
        "Report: patient anxious before surgery",
    )
    .await;

    let concierge_id = seed_user(&pool, &format!("{tag}-c"), "concierge").await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
    let concierge = auth_header_for(concierge_id, "concierge");

    let patient_orders = format!("/api/v1/orders?patient_id={patient_id}");
    let (status, list) = json_request(&app, "GET", &patient_orders, &concierge, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let row = list
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == order_id.to_string())
        .cloned()
        .expect("concierge lists the order of an assigned patient");
    assert_eq!(row["read_scope"], "concierge_services");
    for key in [
        "total_estimated",
        "payment_tracking",
        "prepayment_amount",
        "case_id",
    ] {
        assert!(row.get(key).is_none(), "{key} leaked: {row}");
    }

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["read_scope"], "concierge_services");
    assert_eq!(line_ids(&detail), vec![transfer_line.to_string()]);
    assert!(detail["needs_description"].is_null(), "{detail}");
    assert!(detail["leistungen"][0]["unit_price"].is_null(), "{detail}");
    assert!(detail["leistungen"][0]["notes"].is_null(), "{detail}");
    let text = detail.to_string();
    for secret in ["Knee", "Implant", "anxious"] {
        assert!(!text.contains(secret), "{secret} leaked: {detail}");
    }

    for path in [
        format!("/api/v1/orders/{order_id}/economics"),
        format!("/api/v1/orders/{order_id}/leistungen"),
        format!("/api/v1/orders/{order_id}/amendments"),
        format!("/api/v1/orders/{order_id}/group"),
        format!("/api/v1/orders/{order_id}/pipeline"),
        format!("/api/v1/orders?provider_id={clinic_id}"),
    ] {
        let (status, body) = json_request(&app, "GET", &path, &concierge, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
    }
    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/orders?search=Knee%20replacement",
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!body.to_string().contains(&order_id.to_string()), "{body}");
    // Reading does not open any write.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/status"),
        &concierge,
        Some(json!({ "status": "paused", "note": "Synthetic pause" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // The interpreter team lead is not assigned to the patient: an order
    // without interpreter involvement stays closed, while interpreter hours or
    // an interpreter appointment put an order into the team context.
    let teamlead_id = seed_user(&pool, &format!("{tag}-t"), "teamlead_interpreter").await;
    let interpreter_id = seed_user(&pool, &format!("{tag}-i"), "interpreter").await;
    let teamlead = auth_header_for(teamlead_id, "teamlead_interpreter");
    let clinic_only_order = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("ORD-CLINIC-{tag}"),
        "execution",
        "active",
        "Clinic only",
    )
    .await;
    seed_order_line(
        &pool,
        clinic_only_order,
        Some(clinic_id),
        None,
        &format!("Consultation {tag}"),
        "",
    )
    .await;
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{clinic_only_order}"),
        &teamlead,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        clinic_id,
        seed_doctor(&pool, clinic_id, &tag).await,
        admin_id,
        &format!("Interpreted visit {tag}"),
        "confirmed",
        "2026-05-10",
    )
    .await;
    sqlx::query("UPDATE appointments SET order_id = $2, interpreter_id = $3 WHERE id = $1")
        .bind(appointment_id)
        .bind(order_id)
        .bind(interpreter_id)
        .execute(&pool)
        .await
        .unwrap();

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &teamlead,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["read_scope"], "interpreter_team");
    assert_eq!(line_ids(&detail), vec![interpreter_line.to_string()]);
    let text = detail.to_string();
    assert!(detail["leistungen"][0]["unit_price"].is_null(), "{detail}");
    for secret in ["Knee", "Implant", "anxious", "Airport"] {
        assert!(!text.contains(secret), "{secret} leaked: {detail}");
    }
    let (status, list) = json_request(&app, "GET", &patient_orders, &teamlead, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert!(list.to_string().contains(&order_id.to_string()), "{list}");
    assert!(
        !list.to_string().contains(&clinic_only_order.to_string()),
        "{list}"
    );
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/economics"),
        &teamlead,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // Roles with the full view are unchanged.
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &auth_header_for(admin_id, "ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert!(detail.get("read_scope").is_none(), "{detail}");
    assert_eq!(line_ids(&detail).len(), 3);
    assert!(line_ids(&detail).contains(&medical_line.to_string()));

    // The interpreter still has no order access at all.
    let (status, _) = json_request(
        &app,
        "GET",
        "/api/v1/orders",
        &auth_header_for(interpreter_id, "interpreter"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

async fn seed_agency_service(pool: &PgPool, service_key: &str, created_by: Uuid) {
    sqlx::query(
        r#"INSERT INTO agency_service_catalog (
               service_key, service_name, unit_label, unit_price, currency,
               vat_rate, is_active, valid_from, created_by
           ) VALUES ($1, $1, 'unit', 120, 'EUR', 19, true, CURRENT_DATE, $2)"#,
    )
    .bind(service_key)
    .bind(created_by)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn concierge_marks_only_service_lines_delivered() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("concierge-deliver");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let clinic_id = seed_provider(&pool, &format!("{tag}-clinic")).await;
    let partner_id =
        seed_provider_with_type(&pool, &format!("{tag}-partner"), "non_medical", "Germany").await;
    let transfer_key = format!("airport_transfer-{tag}");
    let organisation_key = format!("organisation_treatment_5doc-{tag}");
    seed_agency_service(&pool, &transfer_key, admin_id).await;
    seed_agency_service(&pool, &organisation_key, admin_id).await;
    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("ORD-DELIVER-{tag}"),
        "execution",
        "active",
        "Treatment",
    )
    .await;
    let medical_line = seed_order_line(
        &pool,
        order_id,
        Some(clinic_id),
        None,
        &format!("Consultation {tag}"),
        "",
    )
    .await;
    let partner_line = seed_order_line(
        &pool,
        order_id,
        Some(partner_id),
        None,
        &format!("Hotel {tag}"),
        "",
    )
    .await;
    // The agency's own transfer has no partner; it is a service line too.
    let agency_line = seed_order_line(
        &pool,
        order_id,
        None,
        Some(&transfer_key),
        &format!("Airport transfer {tag}"),
        "",
    )
    .await;
    let interpreter_line = seed_order_line(
        &pool,
        order_id,
        None,
        Some("interpreter_hours"),
        &format!("Interpreter hours {tag}"),
        "",
    )
    .await;
    let organisation_line = seed_order_line(
        &pool,
        order_id,
        None,
        Some(&organisation_key),
        &format!("Treatment organisation {tag}"),
        "",
    )
    .await;

    let concierge_id = seed_user(&pool, &format!("{tag}-c"), "concierge").await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
    let concierge = auth_header_for(concierge_id, "concierge");

    // The concierge's order part lists both service lines.
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(
        line_ids(&detail),
        vec![partner_line.to_string(), agency_line.to_string()]
    );

    let deliver = |line: Uuid| format!("/api/v1/orders/{order_id}/leistungen/{line}/deliver");
    for line in [medical_line, interpreter_line, organisation_line] {
        let (status, body) = json_request(&app, "POST", &deliver(line), &concierge, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{line}: {body}");
        assert_eq!(
            body["message"],
            "A concierge can mark only service and logistics lines as delivered, not medical services"
        );
    }
    for line in [partner_line, agency_line] {
        let (status, body) = json_request(&app, "POST", &deliver(line), &concierge, None).await;
        assert_eq!(status, StatusCode::OK, "{line}: {body}");
    }
    let (status, _) = json_request(&app, "POST", &deliver(Uuid::new_v4()), &concierge, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The patient manager keeps delivering any line.
    let manager_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    let (status, body) = json_request(
        &app,
        "POST",
        &deliver(medical_line),
        &auth_header_for(manager_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let delivered: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM order_leistungen WHERE order_id = $1 AND delivered_at IS NOT NULL",
    )
    .bind(order_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut delivered = delivered;
    delivered.sort();
    let mut expected = vec![medical_line, partner_line, agency_line];
    expected.sort();
    assert_eq!(delivered, expected);
}

#[tokio::test]
async fn cancelled_service_lines_do_not_hold_the_order_pipeline_open() {
    let Some((app, pool, admin_id, admin)) = test_context().await else {
        return;
    };
    let tag = unique_tag("pipeline-cancelled-line");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let transfer_id =
        seed_provider_with_type(&pool, &format!("{tag}-transfer"), "non_medical", "Germany").await;
    let order_id = seed_order(
        &pool,
        patient_id,
        admin_id,
        &format!("ORD-PIPE-{tag}"),
        "execution",
        "active",
        "Transfer only",
    )
    .await;
    let delivered_line = seed_order_line(
        &pool,
        order_id,
        Some(transfer_id),
        None,
        &format!("Airport transfer {tag}"),
        "",
    )
    .await;
    let cancelled_line = seed_order_line(
        &pool,
        order_id,
        Some(transfer_id),
        None,
        &format!("Return transfer {tag}"),
        "",
    )
    .await;
    sqlx::query(
        "UPDATE order_leistungen SET status = 'delivered', delivered_at = now() WHERE id = $1",
    )
    .bind(delivered_line)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2,
               cancellation_reason = 'Patient flies home with family'
           WHERE id = $1"#,
    )
    .bind(cancelled_line)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, pipeline) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/pipeline"),
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{pipeline}");
    assert_eq!(pipeline["services"]["total"], 1, "{pipeline}");
    assert_eq!(pipeline["services"]["cancelled"], 1, "{pipeline}");
    let stage = |key: &str| {
        pipeline["stages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|stage| stage["key"] == key)
            .cloned()
            .unwrap()
    };
    // The cancelled line is neither undelivered nor waiting for an invoice.
    assert_eq!(stage("execution")["state"], "done", "{pipeline}");
    assert_eq!(
        stage("closure")["missing"],
        json!(["service_not_invoiced", "order_not_completed"]),
        "{pipeline}"
    );
    let provider_services: i64 = pipeline["care_team"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|member| member["provider_id"] == transfer_id.to_string())
        .map(|member| member["services"].as_i64().unwrap())
        .sum();
    assert_eq!(provider_services, 1, "{pipeline}");
}
