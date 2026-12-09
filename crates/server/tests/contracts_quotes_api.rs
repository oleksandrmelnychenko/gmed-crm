use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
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

async fn load_patient_contract_status(pool: &PgPool, patient_id: Uuid) -> Option<String> {
    sqlx::query_scalar("SELECT legal_status->>'contract_status' FROM patients WHERE id = $1")
        .bind(patient_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn seed_lead(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO leads (
                first_name, last_name, email, phone, qualification_status,
                compliance_status, intake_source, created_by
           ) VALUES (
                $1, $2, $3, '+4915112345678', 'qualified', 'signed', 'console', $4
           ) RETURNING id"#,
    )
    .bind(format!("Lead {tag}"))
    .bind("Onboarding")
    .bind(format!("lead-{tag}@example.com"))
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
    sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, fachbereich, address_country)
           VALUES ($1, 'medical', 'Berlin', 'Cardiology', 'Germany')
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
           VALUES ($1, $2, 'Cardiology')
           RETURNING id"#,
    )
    .bind(provider_id)
    .bind(format!("Doctor {tag}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn framework_contract_create_list_and_sign_flow_work() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("framework-contract");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent",
            "valid_from": "2026-04-01",
            "valid_to": "2026-12-31",
            "conditions": {
                "language": "de",
                "jurisdiction": "DE"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let contract_id = body["id"].as_str().unwrap().to_string();
    assert!(body["contract_number"].as_str().unwrap().starts_with("FC-"));
    assert_eq!(
        load_patient_contract_status(&pool, patient_id)
            .await
            .as_deref(),
        Some("sent")
    );

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/framework-contracts?patient_id={patient_id}&status=sent"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], contract_id);

    // Owner decision 2026-10-11: "signed" only with proof. Neither a new
    // contract nor a status change becomes signed without a signed document.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm_bearer,
        Some(json!({ "patient_id": patient_id, "status": "signed" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["error"],
        "framework_contract_signature_evidence_required"
    );
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "signed" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"],
        "framework_contract_signature_evidence_required"
    );
    assert_eq!(
        load_patient_contract_status(&pool, patient_id)
            .await
            .as_deref(),
        Some("sent")
    );
    // The scan of the signed paper copy is the proof.
    support::seed_signed_framework_contract_document(&pool, Some(patient_id), None, pm_id).await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/status"),
        &billing_bearer,
        Some(json!({
            "status": "signed"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "signed");
    assert!(body["signed_at"].as_str().is_some());
    assert_eq!(
        load_patient_contract_status(&pool, patient_id)
            .await
            .as_deref(),
        Some("signed")
    );

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/framework-contracts/{contract_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["patient_id"], patient_id.to_string());
    assert_eq!(body["status"], "signed");
}

#[tokio::test]
async fn patient_contract_status_is_derived_across_multiple_framework_contracts() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("patient-contract-status-sync");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let valid_from = (gmed_server::app_time::today() - chrono::Duration::days(1)).to_string();
    let valid_to = (gmed_server::app_time::today() + chrono::Duration::days(90)).to_string();

    let (status, signed_contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent",
            "valid_from": valid_from,
            "valid_to": valid_to
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {signed_contract}");
    let signed_contract_id = signed_contract["id"].as_str().unwrap();
    // Signed only with its signed document (owner decision 2026-10-11).
    support::seed_signed_framework_contract_document(&pool, Some(patient_id), None, pm_id).await;
    let (status, signed) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{signed_contract_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "signed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {signed}");
    assert_eq!(
        load_patient_contract_status(&pool, patient_id)
            .await
            .as_deref(),
        Some("signed"),
        "an initially signed framework contract must update the patient profile"
    );

    let (status, sent_contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {sent_contract}");
    let sent_contract_id = sent_contract["id"].as_str().unwrap();
    assert_eq!(
        load_patient_contract_status(&pool, patient_id)
            .await
            .as_deref(),
        Some("signed"),
        "a current signed contract must take precedence over a newer sent contract"
    );

    // Ending a contract goes through the terminate action, never a plain
    // status change, and it needs a reason.
    let (status, rejected) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{signed_contract_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "terminated" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {rejected}"
    );
    let (status, rejected) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{signed_contract_id}/terminate"),
        &pm_bearer,
        Some(json!({ "reason": " " })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {rejected}"
    );
    let (status, terminated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{signed_contract_id}/terminate"),
        &pm_bearer,
        Some(json!({ "reason": "Patient ended the cooperation" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {terminated}");
    assert_eq!(terminated["status"], "terminated", "response: {terminated}");
    assert_eq!(
        terminated["termination_reason"], "Patient ended the cooperation",
        "response: {terminated}"
    );
    assert!(
        terminated["terminated_at"].is_string(),
        "response: {terminated}"
    );
    let (status, reopened) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{signed_contract_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "signed" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {reopened}");
    assert_eq!(
        load_patient_contract_status(&pool, patient_id)
            .await
            .as_deref(),
        Some("sent"),
        "an actionable sent replacement must win over a terminated historical contract"
    );

    // The replacement's own signed document (the first one predates it).
    support::seed_signed_framework_contract_document(&pool, Some(patient_id), None, pm_id).await;
    let (status, signed_replacement) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{sent_contract_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "signed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {signed_replacement}");
    assert_eq!(
        load_patient_contract_status(&pool, patient_id)
            .await
            .as_deref(),
        Some("signed")
    );
}

#[tokio::test]
async fn framework_contract_can_be_completed_for_lead_without_creating_patient() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("lead-framework-contract");
    let lead_id = seed_lead(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let client_reference = format!("lead-onboarding:{lead_id}:framework");

    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm_bearer,
        Some(json!({
            "lead_id": lead_id,
            "status": "sent",
            "client_reference": client_reference,
            "valid_from": "2026-07-10"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {created}");
    let contract_id = created["id"].as_str().expect("contract id");
    assert_eq!(created["lead_id"], lead_id.to_string());
    assert!(created["patient_id"].is_null());

    let (status, replayed) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm_bearer,
        Some(json!({
            "lead_id": lead_id,
            "status": "sent",
            "client_reference": client_reference
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {replayed}");
    assert_eq!(replayed["id"], contract_id);
    assert_eq!(replayed["idempotent_replay"], true);

    let (status, listed) = json_request(
        &app,
        "GET",
        &format!("/api/v1/framework-contracts?lead_id={lead_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {listed}");
    assert_eq!(listed.as_array().expect("contracts").len(), 1);
    assert_eq!(listed[0]["lead_id"], lead_id.to_string());

    // GMED countersigns only after the client signed the order and the payer
    // declaration is complete (lead_payer.rs).
    let (status, blocked) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "signed" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {blocked}");
    assert_eq!(blocked["error"], "payer_gate_blocked");
    assert_eq!(
        blocked["reasons"],
        json!([
            "client_order_signature_missing",
            "payer_declaration_missing"
        ])
    );
    sqlx::query(
        "INSERT INTO lead_payer_declarations (lead_id, payer_kind, source_of_funds)
         VALUES ($1, 'self', 'savings')",
    )
    .bind(lead_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO orders (order_number, contract_id, source_lead_id, signed_patient, created_by)
         VALUES ($1, $2, $3, true, $4)",
    )
    .bind(format!("A-{tag}"))
    .bind(Uuid::parse_str(contract_id).unwrap())
    .bind(lead_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    // Gate passed, but "signed" still needs the signed document (owner decision 2026-10-11).
    let (status, unproven) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "signed" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {unproven}");
    assert_eq!(
        unproven["error"],
        "framework_contract_signature_evidence_required"
    );
    support::seed_signed_framework_contract_document(&pool, None, Some(lead_id), pm_id).await;

    let (status, signed) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "signed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {signed}");
    assert_eq!(signed["status"], "signed");
    assert_eq!(signed["lead_id"], lead_id.to_string());

    let patient_count: i64 = sqlx::query_scalar("SELECT count(*) FROM patients WHERE email = $1")
        .bind(format!("lead-{tag}@example.com"))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(patient_count, 0);
}

#[tokio::test]
async fn lead_order_and_service_are_idempotent_without_creating_patient() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("lead-order");
    let lead_id = seed_lead(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm_bearer,
        Some(json!({
            "lead_id": lead_id,
            "status": "signed",
            "client_reference": format!("lead-onboarding:{lead_id}:framework")
        })),
    )
    .await;
    // No contract starts signed: it is signed through its signed document
    // (owner decision 2026-10-11), and for a lead only after client and payer.
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {contract}"
    );
    assert_eq!(
        contract["error"],
        "framework_contract_signature_evidence_required"
    );
    let (status, contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm_bearer,
        Some(json!({
            "lead_id": lead_id,
            "status": "sent",
            "client_reference": format!("lead-onboarding:{lead_id}:framework")
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {contract}");
    let contract_id = contract["id"].as_str().expect("contract id");
    sqlx::query(
        "INSERT INTO lead_payer_declarations (lead_id, payer_kind, source_of_funds)
         VALUES ($1, 'self', 'employment')",
    )
    .bind(lead_id)
    .execute(&pool)
    .await
    .unwrap();

    let order_payload = json!({
        "source_lead_id": lead_id,
        "contract_id": contract_id,
        "needs_description": "Coordinate orthopedic assessment"
    });
    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(order_payload.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {created}");
    let order_id = created["id"].as_str().expect("order id");
    assert_eq!(created["lead_id"], lead_id.to_string());
    assert!(created["patient_id"].is_null());

    let (status, replayed) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(order_payload),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {replayed}");
    assert_eq!(replayed["id"], order_id);
    assert_eq!(replayed["idempotent_replay"], true);

    let (status, service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Organisation der Behandlung",
            "quantity": 1.0,
            "unit_price": 250.0,
            "client_reference": format!("lead-onboarding:{lead_id}:service:1")
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {service}");

    let (status, order_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {order_detail}");
    assert_eq!(order_detail["lead_id"], lead_id.to_string());
    assert_eq!(order_detail["source_lead_id"], lead_id.to_string());
    assert_eq!(order_detail["contract_id"], contract_id);
    assert!(order_detail["patient_id"].is_null());
    assert_eq!(
        order_detail["patient_name"],
        format!("Lead {tag} Onboarding")
    );
    assert_eq!(
        order_detail["leistungen"]
            .as_array()
            .expect("order services")
            .len(),
        1
    );
    assert_eq!(
        order_detail["leistungen"][0]["description"],
        "Organisation der Behandlung"
    );

    let (status, workflow) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/workflow-checklist"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {workflow}");
    assert_eq!(workflow["blocked_reason"], "patient_required");
    assert_eq!(workflow["open_count"], 0);
    assert_eq!(workflow["items"], json!([]));

    let (status, group) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/group"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {group}");
    assert!(group["head"]["patient_id"].is_null());
    assert_eq!(group["covered_patient_ids"], json!([]));

    let (status, amendments) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/amendments"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {amendments}");
    assert_eq!(amendments, json!([]));

    let (status, service_groups) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/service-groups"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {service_groups}");
    assert_eq!(service_groups, json!([]));

    let (status, phase_error) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/phase"),
        &pm_bearer,
        Some(json!({ "phase": "planning" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {phase_error}"
    );

    let (status, quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({ "valid_until": "2099-12-31" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {quote}");
    let quote_id = quote["id"].as_str().expect("quote id");
    assert_eq!(quote["lead_id"], lead_id.to_string());
    assert!(quote["patient_id"].is_null());
    assert_eq!(quote["total_gross"], "297.5");

    // An estimate is accepted by its signature, never by a click alone.
    let (status, unsigned) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "accepted" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {unsigned}");
    assert_eq!(unsigned["error"], "estimate_signature_required");
    support::seed_signed_order_estimate(&pool, Uuid::parse_str(order_id).unwrap()).await;

    let (status, accepted) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/status"),
        &pm_bearer,
        Some(json!({
            "status": "accepted"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {accepted}");
    assert_eq!(accepted["status"], "accepted");

    let (status, quote_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {quote_detail}");
    assert_eq!(quote_detail["lead_id"], lead_id.to_string());
    assert!(quote_detail["patient_id"].is_null());

    let (status, quotes) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes?lead_id={lead_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {quotes}");
    assert_eq!(quotes.as_array().expect("quotes").len(), 1);
    assert_eq!(quotes[0]["lead_id"], lead_id.to_string());

    // The client's signature of the order is never set by hand (owner decision
    // 2026-10-12, QA C2-14): only the signed order document records it.
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/commercial-basis"),
        &pm_bearer,
        Some(json!({ "signed_patient": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {refused}");
    assert_eq!(refused["error"], "order_signature_evidence_required");
    // What the scan or the QES of the order document leaves behind; the
    // prepayment is one of the signed terms (QA 2026-10-31).
    sqlx::query(
        "UPDATE orders SET signed_patient = true, signed_patient_at = now(), prepayment_required = true WHERE id = $1",
    )
        .bind(Uuid::parse_str(order_id).unwrap())
        .execute(&pool)
        .await
        .unwrap();

    let (status, commercial) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/commercial-basis"),
        &pm_bearer,
        Some(json!({
            "contract_id": contract_id,
            // Re-sending an already recorded signature is harmless.
            "signed_patient": true,
            "signed_agency": true,
            "prepayment_required": true,
            "needs_description": "Driver: airport pickup at 14:30"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {commercial}");
    assert_eq!(commercial["lead_id"], lead_id.to_string());
    assert_eq!(commercial["signed_patient"], true);
    assert_eq!(commercial["signed_agency"], true);
    assert_eq!(commercial["prepayment_required"], true);
    assert!(commercial["signed_patient_at"].as_str().is_some());
    assert!(commercial["signed_agency_at"].as_str().is_some());
    assert!(commercial["signed_at"].as_str().is_some());

    let needs_description: Option<String> =
        sqlx::query_scalar("SELECT needs_description FROM orders WHERE id = $1")
            .bind(Uuid::parse_str(order_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        needs_description.as_deref(),
        Some("Driver: airport pickup at 14:30")
    );

    let (status, orders) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders?lead_id={lead_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {orders}");
    assert_eq!(orders.as_array().expect("orders").len(), 1);
    assert_eq!(orders[0]["lead_id"], lead_id.to_string());
    assert!(orders[0]["patient_id"].is_null());

    let (order_patient_id, service_patient_id): (Option<Uuid>, Option<Uuid>) = sqlx::query_as(
        r#"SELECT o.patient_id, ol.patient_id
           FROM orders o
           JOIN order_leistungen ol ON ol.order_id = o.id
           WHERE o.id = $1"#,
    )
    .bind(Uuid::parse_str(order_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(order_patient_id.is_none());
    assert!(service_patient_id.is_none());

    let patient_count: i64 = sqlx::query_scalar("SELECT count(*) FROM patients WHERE email = $1")
        .bind(format!("lead-{tag}@example.com"))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(patient_count, 0);
}

#[tokio::test]
async fn framework_contract_create_returns_user_facing_patient_validation_errors() {
    let Some((app, _pool, _admin_id, admin_bearer)) = test_context().await else {
        return;
    };

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &admin_bearer,
        Some(json!({
            "status": "sent",
            "valid_from": "2026-04-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "Patient or lead is required");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &admin_bearer,
        Some(json!({
            "patient_id": "",
            "status": "sent",
            "valid_from": "2026-04-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "Patient or lead is required");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &admin_bearer,
        Some(json!({
            "patient_id": "not-a-uuid",
            "status": "sent",
            "valid_from": "2026-04-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "Invalid patient");
}

#[tokio::test]
async fn create_order_rejects_contract_from_other_patient() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("order-contract-mismatch");
    let patient_id = seed_patient(&pool, admin_id, &format!("{tag}-target")).await;
    let other_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-other")).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, other_patient_id, pm_id, admin_id).await;

    let contract_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO framework_contracts (
                patient_id, contract_number, status, created_by
           ) VALUES (
                $1, $2, 'signed', $3
           ) RETURNING id"#,
    )
    .bind(other_patient_id)
    .bind(format!("FC-MISMATCH-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "contract_id": contract_id,
            "needs_description": "Mismatch should fail"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["message"],
        "Framework contract does not belong to patient"
    );
}

#[tokio::test]
async fn quote_creation_from_order_services_computes_totals_and_updates_order() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("quote-create");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Structured quote creation"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let order_id = body["id"].as_str().unwrap().to_string();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Organisation der Behandlung",
            "quantity": 2.0,
            "unit_price": 150.0,
            "provider_id": provider_id,
            "doctor_id": doctor_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, _) = json_request(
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
            "doctor_id": doctor_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &billing_bearer,
        Some(json!({
            "valid_until": "2099-05-15",
            "notes": "Source-derived quote"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let quote_id = body["id"].as_str().unwrap().to_string();
    assert!(body["quote_number"].as_str().unwrap().starts_with("KV-"));
    assert_eq!(body["total_net"], "780");
    assert_eq!(body["total_vat"], "57");
    assert_eq!(body["total_gross"], "837");
    assert_eq!(body["line_items"].as_array().unwrap().len(), 2);

    let order_total: String =
        sqlx::query_scalar("SELECT total_estimated::text FROM orders WHERE id = $1")
            .bind(Uuid::parse_str(&order_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(order_total == "837" || order_total == "837.0" || order_total == "837.00");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes?patient_id={patient_id}&status=draft"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], quote_id);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["order_id"], order_id);
    assert_eq!(body["patient_id"], patient_id.to_string());
}

#[tokio::test]
async fn billing_can_accept_an_unpaid_quote_but_interpreter_cannot_access_quote() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("quote-payment");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Quote payment state"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let order_id = body["id"].as_str().unwrap().to_string();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Single service",
            "quantity": 1.0,
            "unit_price": 100.0,
            "provider_id": provider_id,
            "doctor_id": doctor_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let quote_id = body["id"].as_str().unwrap().to_string();

    support::seed_signed_order_estimate(&pool, Uuid::parse_str(&order_id).unwrap()).await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/status"),
        &billing_bearer,
        Some(json!({
            "status": "accepted",
            "notes": "Signed; awaiting advance payment"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "accepted");
    assert_eq!(body["paid_amount"], "0");
    assert!(body["paid_at"].is_null());

    sqlx::query("UPDATE order_leistungen SET unit_price = 110 WHERE order_id = $1")
        .bind(Uuid::parse_str(&order_id).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let (status, recalculated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {recalculated}");
    assert_eq!(recalculated["status"], "draft");
    assert_eq!(recalculated["total_gross"], "130.9");
    assert_eq!(recalculated["paid_amount"], "0");
    assert!(recalculated["paid_at"].is_null());

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(body["message"].as_str().is_some());
}

/// QA 2026-10-25: the quote is not confirmed while the newest generated
/// Kostenvoranschlag of the order is outdated (made before the last change of
/// the prepayment terms, `document_terms_current`); a fresh estimate lets the
/// confirmation through. An order without an estimate document is confirmed
/// as before (the test above).
#[tokio::test]
async fn quote_is_not_accepted_while_the_estimate_document_is_outdated() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("quote-estimate-outdated");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Outdated estimate"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let order_id = body["id"].as_str().unwrap().to_string();
    let order_uuid = Uuid::parse_str(&order_id).unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Single service",
            "quantity": 1.0,
            "unit_price": 100.0,
            "provider_id": provider_id,
            "doctor_id": doctor_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let quote_id = body["id"].as_str().unwrap().to_string();

    let insert_estimate = |name: &'static str, signed: bool, dated_back: bool| {
        let pool = pool.clone();
        async move {
            let id = Uuid::new_v4();
            sqlx::query(
                r#"INSERT INTO documents (
                        id, version_root_document_id, patient_id, order_id, auto_name,
                        art, category, status, visibility, is_medical, uploaded_by,
                        generated_template_id, signed_at, created_at
                   ) SELECT $1, $1, $2, $3, $4, 'cost_estimate', 'finance', 'active',
                             'internal', false, $5, 'order_cost_estimate',
                             CASE WHEN $6 THEN now() END,
                             -- Dated like a generated document: never before
                             -- the last change of the order's terms, also
                             -- when the clock steps back in between. The
                             -- stale version is dated a minute back, so the
                             -- next change is later whatever the clock does.
                             CASE WHEN $7 THEN now() - interval '1 minute'
                                  ELSE GREATEST(now(), o.client_terms_changed_at,
                                                o.prepayment_terms_changed_at,
                                                o.payer_terms_changed_at,
                                                o.contracting_party_changed_at,
                                                (SELECT MAX(d.created_at)
                                                        + interval '1 millisecond'
                                                 FROM documents d
                                                 WHERE d.order_id = o.id))
                             END
                     FROM orders o WHERE o.id = $3"#,
            )
            .bind(id)
            .bind(patient_id)
            .bind(order_uuid)
            .bind(name)
            .bind(admin_id)
            .bind(signed)
            .bind(dated_back)
            .execute(&pool)
            .await
            .unwrap();
            id
        }
    };
    // Signed, yet older than the order's terms: the signature confirms nothing.
    let first = insert_estimate("Kostenvoranschlag V01", true, true).await;
    // Staff require a prepayment after the estimate was generated.
    sqlx::query(
        "UPDATE orders SET prepayment_required = true, prepayment_amount = 50.00 WHERE id = $1",
    )
    .bind(order_uuid)
    .execute(&pool)
    .await
    .unwrap();
    let current: Option<bool> = sqlx::query_scalar("SELECT document_terms_current($1)")
        .bind(first)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(current, Some(false));

    let status_path = format!("/api/v1/quotes/{quote_id}/status");
    let accept = || {
        json_request(
            &app,
            "POST",
            &status_path,
            &pm_bearer,
            Some(json!({ "status": "accepted" })),
        )
    };
    let (status, refused) = accept().await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "estimate_document_outdated", "{refused}");
    let quote_status: String = sqlx::query_scalar("SELECT status FROM quotes WHERE id = $1")
        .bind(Uuid::parse_str(&quote_id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(quote_status, "draft");

    // A fresh estimate shows the order's terms again; unsigned, it does not
    // confirm the quote (owner decision 2026-11-11).
    insert_estimate("Kostenvoranschlag V02", false, false).await;
    let (status, refused) = accept().await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "estimate_signature_required", "{refused}");
    insert_estimate("Kostenvoranschlag V03", true, false).await;
    let (status, accepted) = accept().await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    assert_eq!(accepted["status"], "accepted");
}

/// Release QA 2026-11-11 (F1): on a patient's order «Новое предложение»
/// closed the estimate the client had signed by scan, and the new quote was
/// accepted by a click on the strength of that older signature. A signed
/// estimate that still matches the order is not replaced, and a quote is
/// accepted only on the signed document generated for it.
#[tokio::test]
async fn a_new_quote_neither_replaces_a_signed_estimate_nor_rides_on_its_signature() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("quote-signed-kept");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({ "patient_id": patient_id, "needs_description": "Signed estimate" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let order_id = body["id"].as_str().unwrap().to_string();
    let order_uuid = Uuid::parse_str(&order_id).unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Single service",
            "quantity": 1.0,
            "unit_price": 100.0,
            "provider_id": provider_id,
            "doctor_id": doctor_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let new_quote = |notes: &'static str| {
        let app = app.clone();
        let pm_bearer = pm_bearer.clone();
        let path = format!("/api/v1/orders/{order_id}/quotes");
        async move {
            let (status, body) = json_request(
                &app,
                "POST",
                &path,
                &pm_bearer,
                Some(json!({ "notes": notes })),
            )
            .await;
            assert!(status.is_success(), "{body}");
            body["id"].as_str().unwrap().to_string()
        }
    };
    let set_status = |quote_id: String, status: &'static str| {
        let app = app.clone();
        let pm_bearer = pm_bearer.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/quotes/{quote_id}/status"),
                &pm_bearer,
                Some(json!({ "status": status })),
            )
            .await
        }
    };
    let status_of = |quote_id: String| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, String>("SELECT status FROM quotes WHERE id = $1::uuid")
                .bind(quote_id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };

    // The client signs the estimate of the first quote.
    let first = new_quote("first").await;
    support::seed_signed_order_estimate(&pool, order_uuid).await;
    let (status, body) = set_status(first.clone(), "accepted").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // «Новое предложение» for the unchanged order: the signed estimate stays.
    let again = new_quote("second").await;
    assert_eq!(again, first);
    assert_eq!(status_of(first.clone()).await, "accepted");
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM quotes WHERE order_id = $1 AND status <> 'superseded'",
    )
    .bind(order_uuid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(open, 1);

    // An accepted quote is binding (audit 2026-11-29): staff cannot reject it
    // to make room for another one.
    let (status, body) = set_status(first.clone(), "rejected").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "quote_accepted_locked", "{body}");
    assert_eq!(status_of(first.clone()).await, "accepted");

    // It is replaced only by a new quote of the changed order. The new one
    // is not accepted on the signature given for the replaced one …
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Added service",
            "quantity": 1.0,
            "unit_price": 50.0,
            "provider_id": provider_id,
            "doctor_id": doctor_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let second = new_quote("third").await;
    assert_ne!(second, first);
    for requested in ["sent", "accepted"] {
        let (status, body) = set_status(second.clone(), requested).await;
        if requested == "accepted" {
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            // The signed estimate predates the added service
            // (`estimate_document_outdated`); should the test database clock
            // step back, it still names the replaced quote
            // (`estimate_signature_required`).
            assert!(
                matches!(
                    body["error"].as_str(),
                    Some("estimate_document_outdated" | "estimate_signature_required")
                ),
                "{body}"
            );
        } else {
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    }
    assert_eq!(status_of(second.clone()).await, "sent");
    assert_eq!(status_of(first.clone()).await, "superseded");

    // … only on the estimate signed for it.
    support::seed_signed_order_estimate(&pool, order_uuid).await;
    let (status, body) = set_status(second.clone(), "accepted").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Owner 2026-11-11 (QA F3): an outdated signed estimate blocks the start of
/// execution until a new estimate is signed; a renamed service at the same
/// price leaves it current.
#[tokio::test]
async fn an_outdated_signed_estimate_blocks_execution_until_a_new_one_is_signed() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("estimate-outdated-gate");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({ "patient_id": patient_id, "needs_description": "Estimate gate" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let order_id = body["id"].as_str().unwrap().to_string();
    let order_uuid = Uuid::parse_str(&order_id).unwrap();
    let add_service = |description: &'static str, price: f64| {
        let app = app.clone();
        let pm_bearer = pm_bearer.clone();
        let path = format!("/api/v1/orders/{order_id}/leistungen");
        async move {
            let (status, body) = json_request(
                &app,
                "POST",
                &path,
                &pm_bearer,
                Some(json!({
                    "description": description,
                    "quantity": 1.0,
                    "unit_price": price,
                    "provider_id": provider_id,
                    "doctor_id": doctor_id
                })),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{body}");
            body["id"].as_str().unwrap().to_string()
        }
    };
    let first_service = add_service("Gate service", 100.0).await;

    let new_quote = || {
        let app = app.clone();
        let pm_bearer = pm_bearer.clone();
        let path = format!("/api/v1/orders/{order_id}/quotes");
        async move {
            let (status, body) =
                json_request(&app, "POST", &path, &pm_bearer, Some(json!({}))).await;
            assert!(status.is_success(), "{body}");
            body["id"].as_str().unwrap().to_string()
        }
    };
    let set_status = |quote_id: String, status: &'static str| {
        let app = app.clone();
        let pm_bearer = pm_bearer.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/quotes/{quote_id}/status"),
                &pm_bearer,
                Some(json!({ "status": status })),
            )
            .await
        }
    };
    let outdated = || {
        let app = app.clone();
        let pm_bearer = pm_bearer.clone();
        let path = format!("/api/v1/orders/{order_id}");
        async move {
            let (status, body) = json_request(&app, "GET", &path, &pm_bearer, None).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body["process_gates"]["estimate_outdated"].clone()
        }
    };
    let start_execution = || {
        let app = app.clone();
        let pm_bearer = pm_bearer.clone();
        let path = format!("/api/v1/orders/{order_id}/phase");
        async move {
            json_request(
                &app,
                "POST",
                &path,
                &pm_bearer,
                Some(json!({ "phase": "execution" })),
            )
            .await
        }
    };
    let names_estimate = |body: &Value| {
        body["blocking_reasons"].as_array().is_some_and(|reasons| {
            reasons.iter().any(|reason| {
                reason
                    .as_str()
                    .is_some_and(|text| text.contains("signed cost estimate"))
            })
        })
    };

    let first = new_quote().await;
    support::seed_signed_order_estimate(&pool, order_uuid).await;
    let (status, body) = set_status(first.clone(), "accepted").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query("UPDATE orders SET phase = 'intake' WHERE id = $1")
        .bind(order_uuid)
        .execute(&pool)
        .await
        .unwrap();
    assert!(outdated().await.is_null());

    // A renamed service at the same price: the estimate stays current.
    sqlx::query(
        "UPDATE order_leistungen SET description = 'Gate service (renamed)' WHERE id = $1::uuid",
    )
    .bind(&first_service)
    .execute(&pool)
    .await
    .unwrap();
    assert!(outdated().await.is_null());
    let (_, body) = start_execution().await;
    assert!(!names_estimate(&body), "{body}");
    assert_ne!(body["code"], "estimate_outdated", "{body}");

    // A new service changes the money: the start of execution is refused.
    add_service("Second gate service", 50.0).await;
    let stale = outdated().await;
    assert_eq!(stale["quote_id"], json!(first), "{stale}");
    // The blocker names what changed (QA 2026-11-11, B-17).
    assert_eq!(stale["reasons"], json!(["lines"]), "{stale}");
    let (status, body) = start_execution().await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "estimate_outdated", "{body}");
    assert!(names_estimate(&body), "{body}");

    // A new quote with its signed estimate clears it.
    let second = new_quote().await;
    assert_ne!(second, first);
    support::seed_signed_order_estimate(&pool, order_uuid).await;
    let (status, body) = set_status(second, "accepted").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(outdated().await.is_null());
    let (_, body) = start_execution().await;
    assert!(!names_estimate(&body), "{body}");
    assert_ne!(body["code"], "estimate_outdated", "{body}");
}

/// QA 2026-12-08, T1-05: a draft quote the order outgrew is reported apart
/// from the signed-estimate blocker, so marking it sent can ask first.
#[tokio::test]
async fn an_outdated_draft_estimate_is_reported_before_it_is_sent() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("open-estimate-outdated");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({ "patient_id": patient_id, "needs_description": "Draft estimate" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let order_id = body["id"].as_str().unwrap().to_string();
    let services_path = format!("/api/v1/orders/{order_id}/leistungen");
    let service = |description: &str, price: f64| {
        json!({
            "description": description,
            "quantity": 1.0,
            "unit_price": price,
            "provider_id": provider_id,
            "doctor_id": doctor_id
        })
    };
    let order_path = format!("/api/v1/orders/{order_id}");

    let (status, body) = json_request(
        &app,
        "POST",
        &services_path,
        &pm_bearer,
        Some(service("Draft service", 100.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert!(status.is_success(), "{body}");
    let draft = body["id"].as_str().unwrap().to_string();

    let (status, order) = json_request(&app, "GET", &order_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{order}");
    assert!(
        order["process_gates"]["open_estimate_outdated"].is_null(),
        "{order}"
    );

    // A service added after the draft: the draft is outdated, the signed
    // estimate blocker stays empty.
    let (status, body) = json_request(
        &app,
        "POST",
        &services_path,
        &pm_bearer,
        Some(service("Later service", 50.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, order) = json_request(&app, "GET", &order_path, &pm_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{order}");
    let gates = &order["process_gates"];
    assert_eq!(
        gates["open_estimate_outdated"]["quote_id"],
        json!(draft),
        "{gates}"
    );
    assert_eq!(
        gates["open_estimate_outdated"]["reasons"],
        json!(["lines"]),
        "{gates}"
    );
    assert!(gates["estimate_outdated"].is_null(), "{gates}");
}

#[tokio::test]
async fn quote_commercial_invariants_use_persisted_order_lines() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("quote-invariants");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, order) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Persisted quote invariant"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {order}");
    let order_id = order["id"].as_str().unwrap();
    let client_reference = format!("lead-wizard:{tag}:service:1");

    let (status, service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Persisted service",
            "quantity": 1.0,
            "unit_price": 100.0,
            "vat_rate": 19.0,
            "client_reference": client_reference
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {service}");
    let service_id = service["id"].as_str().unwrap();

    let (status, order_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {order_detail}");
    assert_eq!(
        order_detail["leistungen"][0]["client_reference"],
        client_reference
    );

    let (status, stale_custom_quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({
            "line_items": [{
                "description": "Persisted service",
                "quantity": 1.0,
                "unit_price": 99.0,
                "vat_rate": 19.0
            }]
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "response: {stale_custom_quote}"
    );

    let (status, quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {quote}");
    assert_eq!(quote["total_gross"], "119");
    let quote_id = quote["id"].as_str().unwrap();

    let (status, excessive_prepayment) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/commercial-basis"),
        &pm_bearer,
        Some(json!({
            "prepayment_required": true,
            "prepayment_amount": "120"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {excessive_prepayment}"
    );

    let (status, excessive_payment) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/status"),
        &pm_bearer,
        Some(json!({
            "status": "accepted",
            "paid_amount": 120.0
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {excessive_payment}"
    );

    sqlx::query("UPDATE order_leistungen SET unit_price = 110 WHERE id = $1")
        .bind(Uuid::parse_str(service_id).unwrap())
        .execute(&pool)
        .await
        .unwrap();

    let (status, stale_acceptance) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/status"),
        &pm_bearer,
        Some(json!({
            "status": "accepted"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {stale_acceptance}");
}

#[tokio::test]
async fn order_created_with_a_required_prepayment_needs_a_quote_covering_it() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("create-prepayment");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let sales_id = seed_user(&pool, &tag, "sales").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let sales_bearer = auth_header_for(sales_id, "sales");

    for (bearer, payload, expected) in [
        (
            &pm_bearer,
            json!({ "patient_id": patient_id, "prepayment_required": true }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            &pm_bearer,
            json!({ "patient_id": patient_id, "prepayment_required": true, "prepayment_amount": "0" }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            &sales_bearer,
            json!({ "patient_id": patient_id, "prepayment_required": true, "prepayment_amount": "150" }),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let (status, body) =
            json_request(&app, "POST", "/api/v1/orders", bearer, Some(payload)).await;
        assert_eq!(status, expected, "response: {body}");
    }

    let (status, order) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Prepayment from the orders page",
            "prepayment_required": true,
            "prepayment_amount": "150",
            "prepayment_due_at": "2026-10-15T12:00:00Z"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {order}");
    let order_id = order["id"].as_str().unwrap();
    let (required, amount_matches, due_at_matches): (bool, bool, bool) = sqlx::query_as(
        "SELECT prepayment_required, prepayment_amount = 150,
                prepayment_due_at = '2026-10-15T12:00:00Z'::timestamptz
         FROM orders WHERE id = $1",
    )
    .bind(Uuid::parse_str(order_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(required && amount_matches && due_at_matches);

    let add_service = |description: &'static str| {
        json!({
            "description": description,
            "quantity": 1.0,
            "unit_price": 100.0,
            "vat_rate": 19.0
        })
    };
    let (status, service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(add_service("First service")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {service}");

    // 119 EUR does not cover the required 150 EUR.
    let (status, quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {quote}"
    );

    let (status, service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(add_service("Second service")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {service}");

    let (status, quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {quote}");
    assert_eq!(quote["total_gross"], "238");
}

/// Order total as stored (`orders.total_estimated`) compared with `expected`.
async fn order_estimate_is(pool: &PgPool, order_id: &str, expected: &str) -> bool {
    sqlx::query_scalar("SELECT total_estimated = $2::numeric FROM orders WHERE id = $1")
        .bind(Uuid::parse_str(order_id).unwrap())
        .bind(expected)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// QA D3-06: an extra service on an order with a required prepayment is
/// quoted on its own (the first quote is invoiced). The follow-up quote is
/// smaller than the prepayment, but the prepayment is checked against the
/// whole order, and the order estimate grows by the extra service instead of
/// being replaced by the follow-up quote.
#[tokio::test]
async fn follow_up_quote_below_the_required_prepayment_adds_to_the_order() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("follow-up-prepayment");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, order) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Mia Muster: treatment with a required prepayment",
            "prepayment_required": true,
            "prepayment_amount": "300"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {order}");
    let order_id = order["id"].as_str().unwrap().to_string();

    let add_service = |description: &'static str, quantity: f64, unit_price: f64| {
        json!({
            "description": description,
            "quantity": quantity,
            "unit_price": unit_price,
            "vat_rate": 19.0
        })
    };
    let (status, service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(add_service("Concierge-Begleitung", 1.0, 420.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {service}");

    let (status, first_quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {first_quote}");
    assert_eq!(first_quote["total_gross"], "499.8");
    assert!(order_estimate_is(&pool, &order_id, "499.80").await);

    // The first quote is fully invoiced (released final invoice).
    sqlx::query("UPDATE order_leistungen SET status = 'invoiced' WHERE order_id = $1")
        .bind(Uuid::parse_str(&order_id).unwrap())
        .execute(&pool)
        .await
        .unwrap();

    let (status, service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(add_service("Dolmetscherbetreuung", 2.0, 95.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {service}");

    // 226,10 € extra service next to the 300 € prepayment: accepted.
    let (status, follow_up) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {follow_up}");
    assert_eq!(follow_up["total_gross"], "226.1");
    assert_eq!(follow_up["line_items"].as_array().unwrap().len(), 1);
    // The order estimate is the whole order, not the follow-up quote.
    assert!(order_estimate_is(&pool, &order_id, "725.90").await);

    let follow_up_id = follow_up["id"].as_str().unwrap();
    support::seed_signed_order_estimate(&pool, Uuid::parse_str(&order_id).unwrap()).await;
    let (status, accepted) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{follow_up_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "accepted" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {accepted}");
    assert_eq!(accepted["status"], "accepted");

    // The prepayment can still go up to the order total, not beyond it.
    for (amount, expected) in [
        ("700", StatusCode::OK),
        ("800", StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/orders/{order_id}/commercial-basis"),
            &pm_bearer,
            Some(json!({
                "prepayment_required": true,
                "prepayment_amount": amount
            })),
        )
        .await;
        assert_eq!(status, expected, "prepayment {amount}: {body}");
    }
}

/// QA D3-06: without a prepayment, a follow-up quote for an extra service
/// left the order estimate at the follow-up quote's total. Every quote keeps
/// the estimate at the order's services.
#[tokio::test]
async fn follow_up_quote_keeps_the_order_estimate_at_the_whole_order() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("follow-up-estimate");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, order) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Ben Muster: order with an extra transfer"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {order}");
    let order_id = order["id"].as_str().unwrap().to_string();

    for (description, unit_price) in [("Organisation der Behandlung", 550.0), ("Hotel", 100.0)] {
        let (status, service) = json_request(
            &app,
            "POST",
            &format!("/api/v1/orders/{order_id}/leistungen"),
            &pm_bearer,
            Some(json!({
                "description": description,
                "quantity": 1.0,
                "unit_price": unit_price,
                "vat_rate": 0.0
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "response: {service}");
    }
    let (status, quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {quote}");
    assert!(order_estimate_is(&pool, &order_id, "650.00").await);

    sqlx::query("UPDATE order_leistungen SET status = 'invoiced' WHERE order_id = $1")
        .bind(Uuid::parse_str(&order_id).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let (status, service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Flughafentransfer",
            "quantity": 1.0,
            "unit_price": 95.0,
            "vat_rate": 19.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {service}");

    let (status, follow_up) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {follow_up}");
    assert_eq!(follow_up["total_gross"], "113.05");
    // 650,00 € invoiced + 113,05 € extra, not 113,05 € alone.
    assert!(order_estimate_is(&pool, &order_id, "763.05").await);
}

#[tokio::test]
async fn quote_versions_capture_initial_and_status_update_snapshots() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("quote-versions");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Quote version trail"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let order_id = body["id"].as_str().unwrap().to_string();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Versioned service",
            "quantity": 1.0,
            "unit_price": 100.0,
            "provider_id": provider_id,
            "doctor_id": doctor_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &billing_bearer,
        Some(json!({
            "valid_until": "2099-05-15",
            "notes": "Initial commercial snapshot"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let quote_id = body["id"].as_str().unwrap().to_string();
    assert_eq!(body["version_count"], 1);
    assert_eq!(body["current_version_number"], 1);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}/versions"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let versions = body.as_array().unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0]["version_number"], 1);
    assert_eq!(versions[0]["change_reason"], "initial_snapshot");
    assert_eq!(versions[0]["status"], "draft");

    support::seed_signed_order_estimate(&pool, Uuid::parse_str(&order_id).unwrap()).await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/status"),
        &billing_bearer,
        Some(json!({
            "status": "accepted",
            "notes": "Snapshot moved to accepted"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["current_version_number"], 2);
    assert_eq!(body["version_count"], 2);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}/versions"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let versions = body.as_array().unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0]["version_number"], 2);
    assert_eq!(versions[0]["change_reason"], "status_update");
    assert_eq!(versions[0]["status"], "accepted");
    assert_eq!(versions[0]["paid_amount"], "0");
    assert_eq!(versions[1]["version_number"], 1);

    let stored_version_count: i64 =
        sqlx::query_scalar("SELECT count(*)::bigint FROM quote_versions WHERE quote_id = $1")
            .bind(Uuid::parse_str(&quote_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored_version_count, 2);
}

#[tokio::test]
async fn ceo_can_manage_contracts_and_quotes_without_patient_assignment() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("ceo-contracts");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let ceo_bearer = auth_header_for(admin_id, "ceo");
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "CEO quote workspace"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let order_id = body["id"].as_str().unwrap().to_string();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "CEO-managed service",
            "quantity": 1.0,
            "unit_price": 210.0,
            "provider_id": provider_id,
            "doctor_id": doctor_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &ceo_bearer,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent",
            "valid_from": "2026-05-01",
            "valid_to": "2026-12-31"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let contract_id = body["id"].as_str().unwrap().to_string();
    // Signed only with its signed document (owner decision 2026-10-11).
    support::seed_signed_framework_contract_document(&pool, Some(patient_id), None, admin_id).await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/status"),
        &ceo_bearer,
        Some(json!({
            "status": "signed"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "signed");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &ceo_bearer,
        Some(json!({
            "valid_until": "2099-05-31",
            "notes": "CEO-created quote"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let quote_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/status"),
        &ceo_bearer,
        Some(json!({
            "status": "sent",
            "notes": "CEO approved for sending"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "sent");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}/versions"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn ceo_assistant_can_read_but_cannot_mutate_contracts_and_quotes() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("assistant-contracts");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;

    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Assistant read-only visibility"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let order_id = body["id"].as_str().unwrap().to_string();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Assistant quote line",
            "quantity": 1.0,
            "unit_price": 180.0,
            "provider_id": provider_id,
            "doctor_id": doctor_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &billing_bearer,
        Some(json!({
            "valid_until": "2099-06-15",
            "notes": "Read-only quote"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let quote_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "status": "sent",
            "valid_from": "2026-05-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let contract_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/framework-contracts?patient_id={patient_id}"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/framework-contracts/{contract_id}"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["patient_id"], patient_id.to_string());

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/framework-contracts"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes?patient_id={patient_id}"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["patient_id"], patient_id.to_string());

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}/versions"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);

    for (method, path, payload) in [
        (
            "POST",
            "/api/v1/framework-contracts".to_string(),
            Some(json!({
                "patient_id": patient_id,
                "status": "draft"
            })),
        ),
        (
            "POST",
            format!("/api/v1/framework-contracts/{contract_id}/status"),
            Some(json!({ "status": "signed" })),
        ),
        (
            "POST",
            format!("/api/v1/orders/{order_id}/quotes"),
            Some(json!({})),
        ),
        (
            "POST",
            format!("/api/v1/quotes/{quote_id}/status"),
            Some(json!({ "status": "accepted" })),
        ),
    ] {
        let (status, _) = json_request(&app, method, &path, &assistant_bearer, payload).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn sales_and_concierge_cannot_access_contracts_or_quotes_workspaces() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("deny-contracts");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let sales_id = seed_user(&pool, &tag, "sales").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;

    let sales_bearer = auth_header_for(sales_id, "sales");
    let concierge_bearer = auth_header_for(concierge_id, "concierge");

    for bearer in [&sales_bearer, &concierge_bearer] {
        let (status, _) =
            json_request(&app, "GET", "/api/v1/framework-contracts", bearer, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, _) = json_request(&app, "GET", "/api/v1/quotes", bearer, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/framework-contracts"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn agency_service_catalog_supports_create_read_only_visibility_and_update() {
    let Some((app, pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("agency-catalog");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &bearer,
        Some(json!({
            "service_name": format!("Interpreter hours {tag}"),
            "description": "Approved interpreter work billed per hour",
            "unit_label": "hour",
            "unit_price": 89.5,
            "currency": "EUR",
            "vat_rate": 19.0,
            "is_active": true,
            "valid_from": "2026-04-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let service_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/agency-services?search={tag}"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], service_id);
    assert!(
        items[0]["service_key"]
            .as_str()
            .unwrap_or_default()
            .starts_with("interpreter_hours_")
    );
    assert_eq!(items[0]["unit_label"], "hour");
    assert_eq!(items[0]["unit_price"].as_str(), Some("89.5"));
    assert_eq!(items[0]["is_active"], true);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{service_id}/update"),
        &assistant_bearer,
        Some(json!({
            "service_key": format!("interpreter_hours_{tag}"),
            "service_name": "Should not update",
            "unit_price": 91.0,
            "valid_from": "2026-04-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{service_id}/update"),
        &billing_bearer,
        Some(json!({
            "service_name": format!("Interpreter hours {tag}"),
            "description": "Approved interpreter work billed per hour",
            "unit_label": "hour",
            "unit_price": 95.0,
            "currency": "EUR",
            "vat_rate": 7.0,
            "is_active": false,
            "valid_from": "2026-04-01",
            "valid_to": "2026-12-31"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/agency-services?search={tag}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["unit_price"].as_str(), Some("95"));
    assert_eq!(items[0]["vat_rate"].as_str(), Some("7"));
    assert_eq!(items[0]["is_active"], false);
    assert_eq!(items[0]["valid_to"], "2026-12-31");
}

async fn listed_agency_service_ids(app: &axum::Router, bearer: &str, tag: &str) -> Vec<String> {
    let (status, body) = json_request(
        app,
        "GET",
        &format!("/api/v1/agency-services?search={tag}"),
        bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body.as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn agency_service_catalog_keeps_the_manual_order_staff_set() {
    let Some((app, pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("agency-order");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");
    let concierge_bearer = auth_header_for(concierge_id, "concierge");

    // Names deliberately out of alphabetical order: a new position goes to the end.
    let mut created = Vec::new();
    for name in ["Charlie", "Alpha", "Bravo"] {
        let (status, body) = json_request(
            &app,
            "POST",
            "/api/v1/agency-services",
            &bearer,
            Some(json!({
                "service_name": format!("{name} {tag}"),
                "unit_label": "hour",
                "unit_price": 10.0,
                "currency": "EUR",
                "vat_rate": 19.0,
                "is_active": true,
                "valid_from": "2026-04-01"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        created.push(body["id"].as_str().unwrap().to_string());
    }
    assert_eq!(
        listed_agency_service_ids(&app, &bearer, &tag).await,
        created
    );

    let reordered = vec![created[2].clone(), created[0].clone(), created[1].clone()];

    // Reading the catalog is not editing it: the CEO assistant and the concierge are refused.
    for refused in [&assistant_bearer, &concierge_bearer] {
        let (status, _) = json_request(
            &app,
            "PUT",
            "/api/v1/agency-services/order",
            refused,
            Some(json!({ "service_ids": reordered })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    assert_eq!(
        listed_agency_service_ids(&app, &bearer, &tag).await,
        created
    );

    let (status, body) = json_request(
        &app,
        "PUT",
        "/api/v1/agency-services/order",
        &billing_bearer,
        Some(json!({ "service_ids": reordered })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["changed"], 3);
    assert_eq!(
        listed_agency_service_ids(&app, &bearer, &tag).await,
        reordered
    );
    // The concierge's priceless list follows the same order.
    assert_eq!(
        listed_agency_service_ids(&app, &concierge_bearer, &tag).await,
        reordered
    );

    // A position created after the reorder goes to the end.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &bearer,
        Some(json!({
            "service_name": format!("Aardvark {tag}"),
            "unit_label": "hour",
            "unit_price": 10.0,
            "valid_from": "2026-04-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let newest = body["id"].as_str().unwrap().to_string();
    let mut expected = reordered.clone();
    expected.push(newest.clone());
    assert_eq!(
        listed_agency_service_ids(&app, &bearer, &tag).await,
        expected
    );

    // A repeated or unknown id is refused and changes nothing.
    let (status, _) = json_request(
        &app,
        "PUT",
        "/api/v1/agency-services/order",
        &bearer,
        Some(json!({ "service_ids": [newest, newest] })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = json_request(
        &app,
        "PUT",
        "/api/v1/agency-services/order",
        &bearer,
        Some(json!({ "service_ids": [newest, Uuid::new_v4()] })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        listed_agency_service_ids(&app, &bearer, &tag).await,
        expected
    );

    let pool_ref = &pool;
    support::wait_until("audit action reorder_agency_services", || async move {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_log WHERE action = 'reorder_agency_services' AND user_id = $1",
        )
        .bind(billing_id)
        .fetch_one(pool_ref)
        .await
        .unwrap();
        count == 1
    })
    .await;
}

#[tokio::test]
async fn concierge_reads_agency_services_and_packages_without_prices_and_never_writes() {
    let Some((app, pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("concierge-catalog");
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let concierge = auth_header_for(concierge_id, "concierge");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &bearer,
        Some(json!({
            "service_name": format!("Transfer {tag}"),
            "description": "Airport transfer",
            "unit_label": "trip",
            "unit_price": 120.0,
            "currency": "EUR",
            "vat_rate": 19.0,
            "is_active": true,
            "valid_from": "2026-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let service_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &bearer,
        Some(json!({
            "package_key": format!("pkg_{}", tag.replace('-', "_")),
            "name": format!("Package {tag}"),
            "base_price_net": 500,
            "items": [{
                "description": "Transfer",
                "included_quantity": 2,
                "unit_label": "trip",
                "overage_unit_price_net": "60.00"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let package_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/agency-services?search={tag}"),
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], service_id);
    assert_eq!(items[0]["unit_label"], "trip");
    for hidden in [
        "unit_price",
        "vat_rate",
        "currency",
        "price_versions",
        "usage_count",
    ] {
        assert!(items[0].get(hidden).is_none(), "{hidden}: {body}");
    }

    let (status, body) =
        json_request(&app, "GET", "/api/v1/service-packages", &concierge, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let package = body
        .as_array()
        .unwrap()
        .iter()
        .find(|package| package["id"] == package_id.as_str())
        .expect("active package listed for the concierge");
    assert_eq!(package["items"][0]["included_quantity"].as_str(), Some("2"));
    for hidden in [
        "base_price_net",
        "base_price_vat",
        "base_price_gross",
        "price_versions",
    ] {
        assert!(package.get(hidden).is_none(), "{hidden}: {package}");
    }
    assert!(package["items"][0].get("overage_unit_price_net").is_none());
    assert!(!package.to_string().contains("price"), "{package}");

    let (status, _) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &concierge,
        Some(json!({ "service_name": "Nope", "unit_price": 1.0, "valid_from": "2026-01-01" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{service_id}/update"),
        &concierge,
        Some(json!({ "service_name": "Nope", "unit_price": 1.0, "valid_from": "2026-01-01" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/agency-services/{service_id}"),
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &concierge,
        Some(json!({ "package_key": "nope", "name": "Nope", "base_price_net": 1, "items": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/service-packages/{package_id}"),
        &concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn order_service_keeps_catalog_snapshot_and_used_catalog_item_is_archived() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("agency-snapshot");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let original_name = format!("Concierge transfer {tag}");
    let original_description = "Airport pickup\n\nwith driver\n\nWaiting time";
    let original_items = json!([
        { "id": "pickup", "text": "Airport pickup\n\nwith driver" },
        { "id": "waiting", "text": "Waiting time" }
    ]);
    let (status, service) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &billing_bearer,
        Some(json!({
            "service_key": format!("concierge_transfer_{tag}"),
            "service_name": original_name.clone(),
            "description": original_description,
            "description_items": original_items,
            "unit_label": "transfer",
            "unit_price": 90.0,
            "currency": "EUR",
            "vat_rate": 19.0,
            "is_active": true,
            "valid_from": "2026-08-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {service}");
    let service_id = service["id"].as_str().expect("service id");

    let (status, order) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Concierge transfer"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {order}");
    let order_id = order["id"].as_str().expect("order id");

    let (status, line) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "agency_service_id": service_id,
            "description": original_name.clone(),
            "quantity": 2.0,
            "unit_price": 88.0,
            "vat_rate": 19.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {line}");

    // GoBD: mutating price/VAT on an already-used valid_from version is refused;
    // a new price requires a new valid_from version.
    let (status, locked) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{service_id}/update"),
        &billing_bearer,
        Some(json!({
            "service_key": format!("concierge_transfer_{tag}"),
            "service_name": format!("Changed transfer {tag}"),
            "description": "Changed catalog wording",
            "unit_label": "ride",
            "unit_price": 120.0,
            "currency": "EUR",
            "vat_rate": 7.0,
            "is_active": true,
            "valid_from": "2026-08-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {locked}");
    assert_eq!(locked["error"], "price_version_used_locked");

    let (status, updated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{service_id}/update"),
        &billing_bearer,
        Some(json!({
            "service_key": format!("concierge_transfer_{tag}"),
            "service_name": format!("Changed transfer {tag}"),
            "description": "Changed catalog wording",
            "unit_label": "ride",
            "unit_price": 120.0,
            "currency": "EUR",
            "vat_rate": 7.0,
            "is_active": true,
            "valid_from": "2026-09-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {updated}");

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {detail}");
    let saved_line = &detail["leistungen"][0];
    assert_eq!(saved_line["agency_service_name"], original_name);
    assert_eq!(
        saved_line["agency_service_description"],
        original_description
    );
    assert_eq!(saved_line["agency_service_unit_label"], "transfer");
    assert_eq!(
        saved_line["agency_service_description_items_snapshot"],
        original_items
    );
    assert_eq!(saved_line["unit_price"], "90");
    assert_eq!(saved_line["unit_price_snapshot"], "90");
    assert_eq!(saved_line["vat_rate_snapshot"], "19");
    // A catalog item without its own tax profile: the position carries the
    // one profile of its rate (owner 2026-11-19, explicit tax profiles), not
    // a historical ("legacy") snapshot.
    let (vat_source, profile_key): (String, Option<String>) = sqlx::query_as(
        r#"SELECT line.vat_source, profile.profile_key
           FROM order_leistungen line
           LEFT JOIN tax_profiles profile ON profile.id = line.tax_profile_id
           WHERE line.id = $1::uuid"#,
    )
    .bind(line["id"].as_str().expect("line id"))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(vat_source, "tax_profile");
    assert_eq!(profile_key.as_deref(), Some("standard_vat"));

    let (status, quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {quote}");
    assert_eq!(quote["line_items"][0]["notes"], original_description);
    assert_eq!(quote["line_items"][0]["description_items"], original_items);

    let (status, removed) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/agency-services/{service_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {removed}");
    assert_eq!(removed["action"], "archived");
    assert!(removed["usage_count"].as_i64().unwrap_or_default() > 0);
    let is_active: bool =
        sqlx::query_scalar("SELECT is_active FROM agency_service_catalog WHERE id = $1")
            .bind(Uuid::parse_str(service_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!is_active);
}

#[tokio::test]
async fn order_service_can_select_an_explicit_catalog_price_version() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("explicit-agency-price");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, first_service) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &billing_bearer,
        Some(json!({
            "service_key": format!("explicit_price_{tag}"),
            "service_name": format!("Explicit price {tag}"),
            "unit_label": "unit",
            "unit_price": 90.0,
            "currency": "EUR",
            "vat_rate": 19.0,
            "is_active": true,
            "valid_from": "2026-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {first_service}");
    let first_service_id = first_service["id"].as_str().expect("service id");

    let (status, future_price) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{first_service_id}/price-versions"),
        &billing_bearer,
        Some(json!({
            "name": "Contracted future price",
            "unit_price": 150,
            "currency": "EUR",
            "vat_rate": 7,
            "valid_from": "2027-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {future_price}");
    let future_price_id = future_price["id"].as_str().expect("price version id");

    let (status, second_service) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &billing_bearer,
        Some(json!({
            "service_key": format!("wrong_price_owner_{tag}"),
            "service_name": format!("Wrong price owner {tag}"),
            "unit_label": "unit",
            "unit_price": 70.0,
            "currency": "EUR",
            "vat_rate": 19.0,
            "is_active": true,
            "valid_from": "2026-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {second_service}");
    let second_service_id = second_service["id"].as_str().expect("service id");

    let (status, order) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Explicit catalog price selection",
            "date_from": "2026-09-04"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {order}");
    let order_id = order["id"].as_str().expect("order id");

    let (status, version_without_service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "agency_service_price_version_id": future_price_id,
            "description": "Missing service",
            "quantity": 1,
            "unit_price": 1
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {version_without_service}"
    );

    let (status, wrong_service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "agency_service_id": second_service_id,
            "agency_service_price_version_id": future_price_id,
            "description": "Wrong service version",
            "quantity": 1,
            "unit_price": 1
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {wrong_service}"
    );

    let (status, line) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "agency_service_id": first_service_id,
            "agency_service_price_version_id": future_price_id,
            "description": "Explicit future price",
            "quantity": 2,
            "unit_price": 1,
            "vat_rate": 19
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {line}");

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {detail}");
    let saved_line = &detail["leistungen"][0];
    assert_eq!(saved_line["agency_service_id"], first_service_id);
    assert_eq!(
        saved_line["agency_service_price_version_id"],
        future_price_id
    );
    assert_eq!(saved_line["unit_price"], "150");
    assert_eq!(saved_line["unit_price_snapshot"], "150");
    assert_eq!(saved_line["vat_rate"], "7");
    assert_eq!(saved_line["vat_rate_snapshot"], "7");
}

#[tokio::test]
async fn service_group_can_select_an_explicit_catalog_price_version() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("group-explicit-price");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_doctor(&pool, provider_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, first_service) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &billing_bearer,
        Some(json!({
            "service_key": format!("group_explicit_{tag}"),
            "service_name": format!("Group explicit {tag}"),
            "unit_label": "doctor",
            "unit_price": 90,
            "currency": "EUR",
            "vat_rate": 19,
            "is_active": true,
            "valid_from": "2026-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {first_service}");
    let first_service_id = first_service["id"].as_str().expect("service id");

    let (status, future_price) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{first_service_id}/price-versions"),
        &billing_bearer,
        Some(json!({
            "name": "Contracted group price",
            "unit_price": 175,
            "currency": "EUR",
            "vat_rate": 7,
            "valid_from": "2027-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {future_price}");
    let future_price_id = future_price["id"].as_str().expect("price version id");

    let (status, second_service) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &billing_bearer,
        Some(json!({
            "service_key": format!("group_wrong_owner_{tag}"),
            "service_name": format!("Group wrong owner {tag}"),
            "unit_label": "doctor",
            "unit_price": 70,
            "currency": "EUR",
            "vat_rate": 19,
            "is_active": true,
            "valid_from": "2026-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {second_service}");
    let second_service_id = second_service["id"].as_str().expect("service id");

    let (status, order) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Explicit group price selection",
            "date_from": "2026-09-04"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {order}");
    let order_id = order["id"].as_str().expect("order id");

    let (status, version_without_service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/service-groups"),
        &pm_bearer,
        Some(json!({
            "group_title": "Missing service",
            "agency_service_price_version_id": future_price_id
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {version_without_service}"
    );

    let (status, wrong_service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/service-groups"),
        &pm_bearer,
        Some(json!({
            "group_title": "Wrong service",
            "agency_service_id": second_service_id,
            "agency_service_price_version_id": future_price_id
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {wrong_service}"
    );

    let (status, group) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/service-groups"),
        &pm_bearer,
        Some(json!({
            "group_title": "Explicit future group price",
            "agency_service_id": first_service_id,
            "agency_service_price_version_id": future_price_id,
            "service_date": "2026-09-04",
            "quantity": 2,
            "unit_price": 1,
            "vat_rate": 19,
            "participants": [{
                "provider_id": provider_id,
                "doctor_id": doctor_id
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {group}");
    let group_id = group["id"].as_str().expect("service group id");

    let (status, group_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/order-service-groups/{group_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {group_detail}");
    assert_eq!(group_detail["agency_service_id"], first_service_id);
    assert_eq!(
        group_detail["agency_service_price_version_id"],
        future_price_id
    );
    assert_eq!(group_detail["unit_price"], "175");
    assert_eq!(group_detail["vat_rate"], "7");

    let (status, generated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/order-service-groups/{group_id}/generate-lines"),
        &pm_bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {generated}");
    assert_eq!(generated["generated_count"], 1);

    let (status, order_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {order_detail}");
    let generated_line = &order_detail["leistungen"][0];
    assert_eq!(generated_line["agency_service_id"], first_service_id);
    assert_eq!(
        generated_line["agency_service_price_version_id"],
        future_price_id
    );
    assert_eq!(generated_line["unit_price"], "175");
    assert_eq!(generated_line["unit_price_snapshot"], "175");
    assert_eq!(generated_line["vat_rate"], "7");
    assert_eq!(generated_line["vat_rate_snapshot"], "7");
}

#[tokio::test]
async fn unused_agency_service_can_be_deleted() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("unused-agency-service");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    let (status, service) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &billing_bearer,
        Some(json!({
            "service_key": format!("unused_{tag}"),
            "service_name": format!("Unused {tag}"),
            "unit_label": "unit",
            "unit_price": 10.0,
            "currency": "EUR",
            "vat_rate": 19.0,
            "is_active": true,
            "valid_from": "2026-08-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {service}");
    let service_id = service["id"].as_str().expect("service id");

    let (status, removed) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/agency-services/{service_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {removed}");
    assert_eq!(removed["action"], "deleted");
    assert_eq!(removed["usage_count"], 0);

    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM agency_service_catalog WHERE id = $1")
            .bind(Uuid::parse_str(service_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn sales_cannot_read_and_concierge_cannot_write_agency_service_catalog() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("agency-catalog-deny");
    let sales_id = seed_user(&pool, &tag, "sales").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;
    let sales_bearer = auth_header_for(sales_id, "sales");
    let concierge_bearer = auth_header_for(concierge_id, "concierge");

    // The concierge reads the catalogue without prices (owner decision 2026-11-12); Sales does not.
    let (status, _) =
        json_request(&app, "GET", "/api/v1/agency-services", &sales_bearer, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = json_request(
        &app,
        "GET",
        "/api/v1/agency-services",
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    for bearer in [&sales_bearer, &concierge_bearer] {
        let (status, _) = json_request(
            &app,
            "POST",
            "/api/v1/agency-services",
            bearer,
            Some(json!({
                "service_key": "test_service",
                "service_name": "Test service",
                "unit_price": 10.0,
                "valid_from": "2026-04-01"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, _) = json_request(
            &app,
            "DELETE",
            &format!("/api/v1/agency-services/{}", Uuid::new_v4()),
            bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn rejected_quote_can_be_deleted_but_accepted_quote_is_preserved() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("delete-quote");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, needs_description, created_by)
           VALUES ($1, $2, 'Quote deletion policy', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let rejected_quote_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO quotes (
                order_id, quote_number, total_net, total_vat, total_gross,
                status, created_by
           ) VALUES ($1, $2, 100, 19, 119, 'rejected', $3)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(format!("REJECTED-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/quotes/{rejected_quote_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "response: {body}");
    let rejected_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quotes WHERE id = $1)")
            .bind(rejected_quote_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!rejected_exists);

    let accepted_quote_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO quotes (
                order_id, quote_number, total_net, total_vat, total_gross,
                status, created_by
           ) VALUES ($1, $2, 100, 19, 119, 'accepted', $3)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(format!("ACCEPTED-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/quotes/{accepted_quote_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");
    assert_eq!(
        body["message"],
        "Only draft, rejected, or expired quotes can be deleted"
    );
    let accepted_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quotes WHERE id = $1)")
            .bind(accepted_quote_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(accepted_exists);
}

async fn create_order_quote(app: &axum::Router, bearer: &str, order_id: &str) -> String {
    let (status, quote) = json_request(
        app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        bearer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {quote}");
    quote["id"].as_str().unwrap().to_string()
}

/// A new quote closes the order's older open quotes; rejected quotes stay
/// rejected, and neither the closed quote nor the quote that replaced it can
/// be deleted, so the replacement history stays complete.
#[tokio::test]
async fn new_quote_supersedes_open_quotes_and_the_replacement_history_is_kept() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("quote-supersede-history");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");

    let (status, order) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Quote replacement history"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {order}");
    let order_id = order["id"].as_str().unwrap().to_string();
    let (status, service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm_bearer,
        Some(json!({
            "description": "Replaced service",
            "quantity": 1.0,
            "unit_price": 100.0,
            "vat_rate": 19.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {service}");

    let rejected_id = create_order_quote(&app, &pm_bearer, &order_id).await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{rejected_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "rejected" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {body}");
    let first_id = create_order_quote(&app, &pm_bearer, &order_id).await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{first_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {body}");
    let second_id = create_order_quote(&app, &pm_bearer, &order_id).await;

    let statuses: Vec<(Uuid, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, status, superseded_by_quote_id FROM quotes WHERE order_id = $1::uuid",
    )
    .bind(&order_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let state_of = |id: &str| {
        statuses
            .iter()
            .find(|(quote_id, _, _)| quote_id.to_string() == id)
            .map(|(_, status, successor)| (status.clone(), successor.map(|v| v.to_string())))
            .unwrap()
    };
    assert_eq!(state_of(&rejected_id), ("rejected".to_string(), None));
    assert_eq!(
        state_of(&first_id),
        ("superseded".to_string(), Some(second_id.clone()))
    );
    assert_eq!(state_of(&second_id), ("draft".to_string(), None));

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{second_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {detail}");
    assert_eq!(detail["superseded_quotes"][0]["id"], first_id);

    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/quotes/{second_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");
    assert_eq!(
        body["message"],
        "A quote that replaced earlier quotes cannot be deleted; reject it instead"
    );
    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/quotes/{first_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");

    // The database keeps 'superseded' terminal even for direct writes.
    let reopened = sqlx::query("UPDATE quotes SET status = 'sent' WHERE id = $1::uuid")
        .bind(&first_id)
        .execute(&pool)
        .await;
    assert!(reopened.is_err(), "a superseded quote must stay closed");

    // A rejected quote is not reopened next to the open quote that replaced it.
    let set_status = |quote_id: String, status: &'static str| {
        let app = app.clone();
        let pm_bearer = pm_bearer.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/quotes/{quote_id}/status"),
                &pm_bearer,
                Some(json!({ "status": status })),
            )
            .await
        }
    };
    let (status, body) = set_status(rejected_id.clone(), "sent").await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");
    let (status, body) = set_status(second_id.clone(), "rejected").await;
    assert_eq!(status, StatusCode::OK, "response: {body}");
    // With no other open quote, a rejected quote may be reopened ...
    let (status, body) = set_status(second_id.clone(), "draft").await;
    assert_eq!(status, StatusCode::OK, "response: {body}");
    let (status, body) = set_status(second_id.clone(), "rejected").await;
    assert_eq!(status, StatusCode::OK, "response: {body}");
    // ... but not once the order is cancelled: nothing more is billed from it.
    sqlx::query(
        r#"UPDATE orders
           SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2,
               cancellation_reason = 'Patient withdrew'
           WHERE id = $1::uuid"#,
    )
    .bind(&order_id)
    .bind(pm_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = set_status(second_id.clone(), "accepted").await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");
    assert_eq!(
        body["message"],
        "The order is cancelled; its closed quotes cannot be reopened"
    );
    let audit_context: serde_json::Value = sqlx::query_scalar(
        r#"SELECT context FROM audit_log
           WHERE action = 'update_quote_status' AND entity_id = $1::uuid
           ORDER BY id DESC LIMIT 1"#,
    )
    .bind(&second_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit_context["previous_status"], "draft");
    assert_eq!(audit_context["status"], "rejected");
}

/// QA 2026-12-08: «Создать смету» again for an unchanged order returns its
/// draft instead of an identical new version, also for two calls at once
/// (T1-19); a new version made without remarks keeps the validity date and
/// the remarks of the quote it replaces (T1-16).
#[tokio::test]
async fn an_unchanged_order_keeps_its_draft_quote_and_a_new_version_keeps_its_remarks() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("quote-repeat-create");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm = auth_header_for(pm_id, "patient_manager");
    let (status, order) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm,
        Some(json!({ "patient_id": patient_id, "needs_description": "Repeated quote" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    let order_id = order["id"].as_str().unwrap().to_string();
    let add_service = |description: &'static str| {
        let app = app.clone();
        let pm = pm.clone();
        let path = format!("/api/v1/orders/{order_id}/leistungen");
        async move {
            let (status, service) = json_request(
                &app,
                "POST",
                &path,
                &pm,
                Some(json!({
                    "description": description,
                    "quantity": 3.0,
                    "unit_price": 95.0,
                    "vat_rate": 19.0,
                    "discount_percent": 10.0
                })),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{service}");
        }
    };
    let quotes_path = format!("/api/v1/orders/{order_id}/quotes");
    let quote_count = || {
        let pool = pool.clone();
        let order_id = order_id.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM quotes WHERE order_id = $1::uuid")
                .bind(order_id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    add_service("Dolmetscherbetreuung").await;

    let valid_until = (gmed_server::app_time::today() + chrono::Duration::days(40)).to_string();
    let (status, first) = json_request(
        &app,
        "POST",
        &quotes_path,
        &pm,
        Some(json!({
            "valid_until": valid_until,
            "notes": "Gültig bis Jahresende.",
            "internal_note": "Rückruf am Montag"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let first_id = first["id"].as_str().unwrap().to_string();

    // «Создать смету» for the unchanged order: the draft comes back.
    let (status, again) = json_request(&app, "POST", &quotes_path, &pm, Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["id"], first_id);
    assert_eq!(again["quote_number"], first["quote_number"]);

    // Two clicks at once make no second quote either.
    let ((left_status, left), (right_status, right)) = tokio::join!(
        json_request(&app, "POST", &quotes_path, &pm, Some(json!({}))),
        json_request(&app, "POST", &quotes_path, &pm, Some(json!({}))),
    );
    assert_eq!(left_status, StatusCode::OK, "{left}");
    assert_eq!(right_status, StatusCode::OK, "{right}");
    assert_eq!(left["id"], first_id);
    assert_eq!(right["id"], first_id);
    assert_eq!(quote_count().await, 1);

    // A changed order gets a new version with the remarks of the old one.
    add_service("Flughafentransfer").await;
    let (status, second) = json_request(&app, "POST", &quotes_path, &pm, Some(json!({}))).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    let second_id = second["id"].as_str().unwrap().to_string();
    assert_ne!(second_id, first_id);
    assert_eq!(second["valid_until"], valid_until.as_str());
    assert_eq!(second["notes"], "Gültig bis Jahresende.");
    assert_eq!(second["internal_note"], "Rückruf am Montag");
    assert_eq!(second["superseded_quotes"][0]["id"], first_id);
    assert_eq!(quote_count().await, 2);
    let stored: (Option<chrono::NaiveDate>, Option<String>, Option<String>) =
        sqlx::query_as("SELECT valid_until, notes, internal_note FROM quotes WHERE id = $1::uuid")
            .bind(&second_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        stored.0.map(|day| day.to_string()),
        Some(valid_until.clone())
    );
    assert_eq!(stored.1.as_deref(), Some("Gültig bis Jahresende."));
    assert_eq!(stored.2.as_deref(), Some("Rückruf am Montag"));

    // Remarks given explicitly still make a new version of their own.
    let (status, third) = json_request(
        &app,
        "POST",
        &quotes_path,
        &pm,
        Some(json!({ "notes": "Neuer Hinweis" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{third}");
    assert_ne!(third["id"], second["id"]);
    assert_eq!(third["notes"], "Neuer Hinweis");
}

#[tokio::test]
async fn signed_contract_with_running_orders_cannot_go_back_and_expired_is_retired() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("contract-rollback");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm = auth_header_for(pm_id, "patient_manager");

    let (status, contract) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm,
        Some(json!({ "patient_id": patient_id, "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{contract}");
    let contract_id = contract["id"].as_str().unwrap().to_string();
    // Signed only with its signed document (owner decision 2026-10-11).
    support::seed_signed_framework_contract_document(&pool, Some(patient_id), None, pm_id).await;
    let (status, signed) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/status"),
        &pm,
        Some(json!({ "status": "signed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, contract_id, phase, status, created_by)
           VALUES ($1, $2, $3::uuid, 'execution', 'active', $4)
           RETURNING id"#,
    )
    .bind(format!("O-{tag}"))
    .bind(patient_id)
    .bind(&contract_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let status_path = format!("/api/v1/framework-contracts/{contract_id}/status");

    for target in ["draft", "sent"] {
        let (status, body) = json_request(
            &app,
            "POST",
            &status_path,
            &pm,
            Some(json!({ "status": target })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "framework_contract_signed_locked", "{body}");
    }
    let (status, body) = json_request(
        &app,
        "POST",
        &status_path,
        &pm,
        Some(json!({ "status": "expired" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm,
        Some(json!({ "patient_id": patient_id, "status": "expired" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let direct =
        sqlx::query("UPDATE framework_contracts SET status = 'expired' WHERE id = $1::uuid")
            .bind(&contract_id)
            .execute(&pool)
            .await;
    assert!(direct.is_err(), "the database no longer accepts expired");

    // A signed contract stays signed also once no order runs under it (audit
    // 2026-11-29): a signature is not withdrawn by a status change.
    sqlx::query("UPDATE orders SET status = 'completed' WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    for target in ["draft", "sent"] {
        let (status, body) = json_request(
            &app,
            "POST",
            &status_path,
            &pm,
            Some(json!({ "status": target })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "framework_contract_signed_locked", "{body}");
    }
    let stored: String =
        sqlx::query_scalar("SELECT status FROM framework_contracts WHERE id = $1::uuid")
            .bind(&contract_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, "signed");
    let withdrawals: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM audit_log
           WHERE action = 'update_framework_contract_status' AND entity_id = $1::uuid
             AND context ->> 'previous_status' = 'signed'
             AND context ->> 'status' IN ('draft', 'sent')"#,
    )
    .bind(&contract_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(withdrawals, 0);

    // It ends by termination; a new contract is created after it.
    let (status, terminated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/terminate"),
        &pm,
        Some(json!({ "reason": "Signed by mistake" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{terminated}");
    assert_eq!(terminated["status"], "terminated", "{terminated}");
    assert_eq!(
        terminated["termination_reason"], "Signed by mistake",
        "{terminated}"
    );
    let (status, replacement) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &pm,
        Some(json!({ "patient_id": patient_id, "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{replacement}");
    assert_ne!(replacement["id"], json!(contract_id), "{replacement}");
}

#[tokio::test]
async fn quotes_expire_after_their_validity_date_and_cannot_be_accepted() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("quote-expiry");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm = auth_header_for(pm_id, "patient_manager");
    let (status, order) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm,
        Some(json!({ "patient_id": patient_id, "needs_description": "Quote expiry" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    let order_id = order["id"].as_str().unwrap().to_string();
    let (status, service) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &pm,
        Some(json!({
            "description": "Expiring service",
            "quantity": 1.0,
            "unit_price": 100.0,
            "vat_rate": 19.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{service}");

    let today = gmed_server::app_time::today();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm,
        Some(json!({ "valid_until": (today - chrono::Duration::days(1)).to_string() })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let (status, quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm,
        Some(json!({ "valid_until": today.to_string() })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{quote}");
    let quote_id = quote["id"].as_str().unwrap().to_string();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/status"),
        &pm,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The validity day passes (valid through valid_until, Europe/Berlin).
    sqlx::query("UPDATE quotes SET valid_until = $2 WHERE id = $1::uuid")
        .bind(&quote_id)
        .bind(today - chrono::Duration::days(1))
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/status"),
        &pm,
        Some(json!({ "status": "accepted" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    let state = gmed_server::state::AppState::new(
        pool.clone(),
        TEST_SECRET,
        gmed_server::settings::SettingsCache::new(gmed_server::settings::TokenSettings::default()),
    );
    let summary = gmed_server::routes::contracts::run_quote_expiry_once(&state)
        .await
        .unwrap();
    assert!(summary.expired >= 1);
    let stored: String = sqlx::query_scalar("SELECT status FROM quotes WHERE id = $1::uuid")
        .bind(&quote_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, "expired");
    let (version_status, author): (String, Option<Uuid>) = sqlx::query_as(
        r#"SELECT status, created_by FROM quote_versions
           WHERE quote_id = $1::uuid ORDER BY version_number DESC LIMIT 1"#,
    )
    .bind(&quote_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(version_status, "expired");
    assert_eq!(author, None);
    let audit_context: Value = sqlx::query_scalar(
        "SELECT context FROM audit_log WHERE action = 'auto_expire_quote' AND entity_id = $1::uuid",
    )
    .bind(&quote_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit_context["previous_status"], "sent");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/status"),
        &pm,
        Some(json!({ "status": "accepted" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, versions) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}/versions"),
        &pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{versions}");
    assert_eq!(versions[0]["created_by_name"], "System");
}

/// The catalogue audit rows of an entity (the request middleware adds its own
/// `http_request` rows next to them).
async fn audit_actions(pool: &PgPool, entity_id: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT action FROM audit_log WHERE entity_id = $1 AND action <> 'http_request' ORDER BY created_at",
    )
    .bind(entity_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn seed_tax_profile(pool: &PgPool, key: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO tax_profiles (profile_key, name, vat_rate, vat_category)
           VALUES ($1, $2, 7, 'standard')
           RETURNING id"#,
    )
    .bind(key)
    .bind(format!("Profile {key}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_service_package(pool: &PgPool, key: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO service_packages (package_key, name, base_price_net)
           VALUES ($1, 'Catalogue removal package', 100)
           RETURNING id"#,
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn finance_catalog_tax_profile_is_deleted_when_unused_and_archived_when_used() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("tax-profile-removal");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing = auth_header_for(billing_id, "billing");
    let key_suffix = Uuid::new_v4().simple().to_string();

    let unused = seed_tax_profile(&pool, &format!("unused_{key_suffix}")).await;
    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/tax-profiles/{unused}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {body}");
    assert_eq!(body["action"], "deleted");
    assert_eq!(body["usage_count"], 0);
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM tax_profiles WHERE id = $1)")
            .bind(unused)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!exists);
    assert_eq!(
        audit_actions(&pool, unused).await,
        vec!["delete_tax_profile"]
    );

    // Used by a package: kept for the history, no longer offered.
    let used = seed_tax_profile(&pool, &format!("used_{key_suffix}")).await;
    let package_key = format!("pkg_tax_{key_suffix}");
    sqlx::query(
        "INSERT INTO service_packages (package_key, name, tax_profile_id) VALUES ($1, 'Uses the profile', $2)",
    )
    .bind(&package_key)
    .bind(used)
    .execute(&pool)
    .await
    .unwrap();
    let (status, listed) = json_request(&app, "GET", "/api/v1/tax-profiles", &billing, None).await;
    assert_eq!(status, StatusCode::OK, "response: {listed}");
    let row = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == used.to_string())
        .expect("listed profile");
    assert_eq!(row["usage_count"], 1);
    assert_eq!(row["is_system"], false);

    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/tax-profiles/{used}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {body}");
    assert_eq!(body["action"], "archived");
    assert_eq!(body["usage_count"], 1);
    let (is_active, package_profile): (bool, Option<Uuid>) = sqlx::query_as(
        r#"SELECT tp.is_active, sp.tax_profile_id
           FROM tax_profiles tp
           JOIN service_packages sp ON sp.package_key = $2
           WHERE tp.id = $1"#,
    )
    .bind(used)
    .bind(&package_key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!is_active);
    assert_eq!(package_profile, Some(used));
    assert_eq!(
        audit_actions(&pool, used).await,
        vec!["archive_tax_profile"]
    );

    // A profile the server resolves by key is never removed.
    let system: Uuid =
        sqlx::query_scalar("SELECT id FROM tax_profiles WHERE profile_key = 'termin_fee_0'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/tax-profiles/{system}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");
    assert_eq!(body["error"], "tax_profile_system");
}

#[tokio::test]
async fn finance_catalog_tax_profile_named_on_a_quote_line_is_only_archived() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("tax-profile-quote");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing = auth_header_for(billing_id, "billing");
    let profile = seed_tax_profile(&pool, &format!("quoted_{}", Uuid::new_v4().simple())).await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, needs_description, created_by)
           VALUES ($1, $2, 'Tax profile on a quote line', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO quotes (
                order_id, quote_number, total_net, total_vat, total_gross,
                status, created_by, line_items
           ) VALUES ($1, $2, 100, 7, 107, 'draft', $3, $4)"#,
    )
    .bind(order_id)
    .bind(format!("Q-{tag}"))
    .bind(admin_id)
    .bind(json!([{ "description": "Line", "tax_profile_id": profile }]))
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/tax-profiles/{profile}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {body}");
    assert_eq!(body["action"], "archived");
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM tax_profiles WHERE id = $1)")
            .bind(profile)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(exists);
}

#[tokio::test]
async fn finance_catalog_package_is_deleted_when_unused_and_archived_when_assigned() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("package-removal");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing = auth_header_for(billing_id, "billing");
    let key_suffix = Uuid::new_v4().simple().to_string();

    let unused = seed_service_package(&pool, &format!("unused_{key_suffix}")).await;
    sqlx::query(
        r#"INSERT INTO service_package_items (package_id, description, included_quantity)
           VALUES ($1, 'Included consultation', 1)"#,
    )
    .bind(unused)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/service-packages/{unused}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {body}");
    assert_eq!(body["action"], "deleted");
    let left: i64 = sqlx::query_scalar(
        r#"SELECT (SELECT COUNT(*) FROM service_packages WHERE id = $1)
                + (SELECT COUNT(*) FROM service_package_items WHERE package_id = $1)"#,
    )
    .bind(unused)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(left, 0);
    assert_eq!(
        audit_actions(&pool, unused).await,
        vec!["delete_service_package"]
    );

    let assigned = seed_service_package(&pool, &format!("assigned_{key_suffix}")).await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query("INSERT INTO patient_service_packages (patient_id, package_id) VALUES ($1, $2)")
        .bind(patient_id)
        .bind(assigned)
        .execute(&pool)
        .await
        .unwrap();
    let (status, listed) =
        json_request(&app, "GET", "/api/v1/service-packages", &billing, None).await;
    assert_eq!(status, StatusCode::OK, "response: {listed}");
    let row = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == assigned.to_string())
        .expect("listed package");
    assert_eq!(row["usage_count"], 1);

    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/service-packages/{assigned}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {body}");
    assert_eq!(body["action"], "archived");
    assert_eq!(body["usage_count"], 1);
    let is_active: bool =
        sqlx::query_scalar("SELECT is_active FROM service_packages WHERE id = $1")
            .bind(assigned)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!is_active);
    assert_eq!(
        audit_actions(&pool, assigned).await,
        vec!["archive_service_package"]
    );
}

#[tokio::test]
async fn finance_catalog_package_price_sold_to_a_patient_stays_in_the_history() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("package-price-used");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing = auth_header_for(billing_id, "billing");
    let package_id =
        seed_service_package(&pool, &format!("priced_{}", Uuid::new_v4().simple())).await;
    let sold: Uuid = sqlx::query_scalar(
        r#"INSERT INTO service_package_price_versions (package_id, name, base_price_net, valid_from)
           VALUES ($1, 'Preis 2026', 100, '2026-01-01') RETURNING id"#,
    )
    .bind(package_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO service_package_price_versions (package_id, name, base_price_net, valid_from)
           VALUES ($1, 'Preis Juni', 120, '2026-06-01')"#,
    )
    .bind(package_id)
    .execute(&pool)
    .await
    .unwrap();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"INSERT INTO patient_service_packages (patient_id, package_id, package_price_version_id)
           VALUES ($1, $2, $3)"#,
    )
    .bind(patient_id)
    .bind(package_id)
    .bind(sold)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/service-packages/{package_id}/price-versions/{sold}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");
    assert_eq!(body["error"], "price_version_used");
    let kept: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM service_package_price_versions WHERE id = $1)",
    )
    .bind(sold)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(kept);
}

/// QA C-03 (2026-11-12): a used agency price keeps its amount and VAT; the
/// edit is refused with a code and the old amount stays in the history. An
/// unused price stays editable.
#[tokio::test]
async fn finance_catalog_used_agency_price_keeps_its_amount() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("agency-price-used");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing = auth_header_for(billing_id, "billing");
    let (status, service) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &billing,
        Some(json!({
            "service_key": format!("used_price_{}", Uuid::new_v4().simple()),
            "service_name": format!("Used price {tag}"),
            "unit_label": "unit",
            "unit_price": 1234.56,
            "currency": "EUR",
            "vat_rate": 19.0,
            "is_active": true,
            "valid_from": "2026-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {service}");
    let service_id = Uuid::parse_str(service["id"].as_str().expect("service id")).unwrap();
    let (status, future) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{service_id}/price-versions"),
        &billing,
        Some(json!({
            "name": "Future price",
            "unit_price": 2000,
            "currency": "EUR",
            "vat_rate": 19,
            "valid_from": "2027-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {future}");
    let future_id = future["id"].as_str().expect("future price id").to_string();
    let used_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM agency_service_price_versions WHERE agency_service_id = $1 AND valid_from = '2026-01-01'",
    )
    .bind(service_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let package_id =
        seed_service_package(&pool, &format!("used_price_{}", Uuid::new_v4().simple())).await;
    sqlx::query(
        r#"INSERT INTO service_package_items (
                package_id, agency_service_id, agency_service_price_version_id,
                description, included_quantity
           ) VALUES ($1, $2, $3, 'Used price item', 1)"#,
    )
    .bind(package_id)
    .bind(service_id)
    .bind(used_id)
    .execute(&pool)
    .await
    .unwrap();

    let edit = |unit_price: f64, valid_from: &str| {
        json!({ "name": "Edited", "unit_price": unit_price, "currency": "EUR",
            "vat_rate": 19, "valid_from": valid_from, "valid_to": "2026-12-31" })
    };
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{service_id}/price-versions/{used_id}"),
        &billing,
        Some(edit(1500.0, "2026-01-01")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");
    assert_eq!(body["error"], "price_version_used_locked");
    let kept: rust_decimal::Decimal =
        sqlx::query_scalar("SELECT unit_price FROM agency_service_price_versions WHERE id = $1")
            .bind(used_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(kept, rust_decimal::Decimal::new(123456, 2));

    // The same amount with another name stays possible …
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{service_id}/price-versions/{used_id}"),
        &billing,
        Some(edit(1234.56, "2026-01-01")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {body}");

    // … and an unused price changes its amount.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{service_id}/price-versions/{future_id}"),
        &billing,
        Some(
            json!({ "name": "Future price", "unit_price": 2100, "currency": "EUR",
            "vat_rate": 19, "valid_from": "2027-01-01" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {body}");
}

/// An archived VAT profile is never chosen for new use (QA round 14): a new
/// price, a new package or a new line refuse it with 409; a price that
/// already carries it keeps it on an edit. The only price says so by code.
#[tokio::test]
async fn finance_catalog_archived_tax_profile_is_refused_for_new_prices() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("tax-profile-archived");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing = auth_header_for(billing_id, "billing");
    let key_suffix = Uuid::new_v4().simple().to_string();
    let archived = seed_tax_profile(&pool, &format!("archived_{key_suffix}")).await;
    let package_id = seed_service_package(&pool, &format!("archived_{key_suffix}")).await;
    sqlx::query("UPDATE service_packages SET tax_profile_id = $2 WHERE id = $1")
        .bind(package_id)
        .bind(archived)
        .execute(&pool)
        .await
        .unwrap();
    let only: Uuid = sqlx::query_scalar(
        r#"INSERT INTO service_package_price_versions
               (package_id, name, base_price_net, tax_profile_id, valid_from)
           VALUES ($1, 'Preis 2026', 100, $2, '2026-01-01') RETURNING id"#,
    )
    .bind(package_id)
    .bind(archived)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE tax_profiles SET is_active = false WHERE id = $1")
        .bind(archived)
        .execute(&pool)
        .await
        .unwrap();

    // The only price version: a code the catalog translates.
    let (status, body) = json_request(
        &app,
        "DELETE",
        &format!("/api/v1/service-packages/{package_id}/price-versions/{only}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");
    assert_eq!(body["error"], "price_version_last");

    // A new price with the archived profile is refused …
    let new_price = |name: &str, valid_from: &str| {
        json!({ "name": name, "base_price_net": 120, "currency": "EUR",
            "tax_profile_id": archived, "valid_from": valid_from })
    };
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/service-packages/{package_id}/price-versions"),
        &billing,
        Some(new_price("Preis Dezember", "2026-12-01")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");
    assert_eq!(body["error"], "tax_profile_inactive");
    let versions: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM service_package_price_versions WHERE package_id = $1",
    )
    .bind(package_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(versions, 1);

    // … while the price that carries it keeps it on an edit.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/service-packages/{package_id}/price-versions/{only}"),
        &billing,
        Some(new_price("Preis 2026 (korrigiert)", "2026-01-01")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {body}");

    // A new package and a new line with it are refused too.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing,
        Some(
            json!({ "package_key": format!("new_{key_suffix}"), "name": "Neues Paket",
            "base_price_net": 50, "tax_profile_id": archived }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");
    assert_eq!(body["error"], "tax_profile_inactive");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing,
        Some(json!({ "package_key": format!("line_{key_suffix}"), "name": "Paket mit Zeile",
            "base_price_net": 50,
            "items": [{ "description": "Zeile", "included_quantity": 1, "tax_profile_id": archived }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "response: {body}");
    assert_eq!(body["error"], "tax_profile_inactive");
}

#[tokio::test]
async fn finance_catalog_removal_needs_the_catalog_edit_right() {
    let Some((app, pool, _admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("catalog-removal-deny");
    let key_suffix = Uuid::new_v4().simple().to_string();
    let profile = seed_tax_profile(&pool, &format!("deny_{key_suffix}")).await;
    let package_id = seed_service_package(&pool, &format!("deny_{key_suffix}")).await;
    for role in ["sales", "concierge", "patient_manager"] {
        let user_id = seed_user(&pool, &tag, role).await;
        let bearer = auth_header_for(user_id, role);
        for path in [
            format!("/api/v1/tax-profiles/{profile}"),
            format!("/api/v1/service-packages/{package_id}"),
        ] {
            let (status, body) = json_request(&app, "DELETE", &path, &bearer, None).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{role} {path}: {body}");
        }
    }
    let left: i64 = sqlx::query_scalar(
        r#"SELECT (SELECT COUNT(*) FROM tax_profiles WHERE id = $1)
                + (SELECT COUNT(*) FROM service_packages WHERE id = $2)"#,
    )
    .bind(profile)
    .bind(package_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(left, 2);
}

/// QA T6-04: nothing is signed in the future, neither the framework contract
/// nor the scan of its signed copy; a client clock a few minutes ahead passes.
#[tokio::test]
async fn a_signature_dated_in_the_future_is_refused() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let tag = unique_tag("future-signature");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let tomorrow = (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339();

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &ceo,
        Some(json!({ "patient_id": patient_id, "status": "sent", "signed_at": tomorrow })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "signed_at_in_future", "{body}");

    let (status, draft) = json_request(
        &app,
        "POST",
        "/api/v1/framework-contracts",
        &ceo,
        Some(json!({ "patient_id": patient_id, "status": "draft" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let contract_id = draft["id"].as_str().unwrap().to_string();

    let scan_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, auto_name, original_filename, art, category, status,
                visibility, is_medical, mime_type, file_size, version_root_document_id,
                version_number, uploaded_by
           ) VALUES (
                $1, $2, 'Rahmenvertrag (Scan)', 'rahmenvertrag-scan.pdf', 'framework_contract',
                'administrative', 'active', 'internal', false, 'application/pdf', 128, $1, 1, $3
           )"#,
    )
    .bind(scan_id)
    .bind(patient_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{scan_id}/mark-signed"),
        &ceo,
        Some(json!({ "compliance_kind": "framework_contract", "signed_at": tomorrow })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "signed_at_in_future", "{body}");
    let scan_signed: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT signed_at FROM documents WHERE id = $1")
            .bind(scan_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(scan_signed.is_none(), "the refused scan stays unsigned");

    support::seed_signed_framework_contract_document(&pool, Some(patient_id), None, admin_id).await;
    let status_path = format!("/api/v1/framework-contracts/{contract_id}/status");
    let (status, body) = json_request(
        &app,
        "POST",
        &status_path,
        &ceo,
        Some(json!({ "status": "signed", "signed_at": tomorrow })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "signed_at_in_future", "{body}");

    let a_minute_ahead = (chrono::Utc::now() + chrono::Duration::minutes(1)).to_rfc3339();
    let (status, body) = json_request(
        &app,
        "POST",
        &status_path,
        &ceo,
        Some(json!({ "status": "signed", "signed_at": a_minute_ahead })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "signed", "{body}");
}

/// QA T2-36: a catalogue service counted in rides, pieces or appointments
/// takes a whole quantity; hours, free-text lines and stored lines keep
/// their fractions.
#[tokio::test]
async fn per_piece_catalog_service_refuses_a_fractional_quantity() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };

    let tag = unique_tag("whole-quantity");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let mut service_ids = Vec::new();
    for (key, unit) in [("ride", "поездка"), ("hour", "hour")] {
        let (status, service) = json_request(
            &app,
            "POST",
            "/api/v1/agency-services",
            &billing_bearer,
            Some(json!({
                "service_key": format!("whole_quantity_{key}_{tag}"),
                "service_name": format!("Whole quantity {key} {tag}"),
                "unit_label": unit,
                "unit_price": 180.0,
                "currency": "EUR",
                "vat_rate": 19.0,
                "is_active": true,
                "valid_from": "2026-08-01"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "response: {service}");
        service_ids.push(service["id"].as_str().expect("service id").to_string());
    }
    let (ride_id, hour_id) = (service_ids[0].clone(), service_ids[1].clone());

    let (status, order) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &pm_bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Transfers"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {order}");
    let order_id = order["id"].as_str().expect("order id").to_string();
    let lines_path = format!("/api/v1/orders/{order_id}/leistungen");
    let add = |service_id: Option<&str>, quantity: f64| {
        json!({
            "agency_service_id": service_id,
            "description": "Airport transfer",
            "quantity": quantity,
            "unit_price": 180.0,
            "vat_rate": 19.0
        })
    };

    let (status, body) = json_request(
        &app,
        "POST",
        &lines_path,
        &pm_bearer,
        Some(add(Some(&ride_id), 0.5)),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "order_service_whole_quantity", "{body}");

    for (service_id, quantity) in [
        (Some(ride_id.as_str()), 2.0),
        (Some(hour_id.as_str()), 1.5),
        (None, 0.5),
    ] {
        let (status, body) = json_request(
            &app,
            "POST",
            &lines_path,
            &pm_bearer,
            Some(add(service_id, quantity)),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "{service_id:?} {quantity}: {body}"
        );
    }

    // A fractional ride stored before the rule still loads with the order.
    let stored_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, agency_service_id, description, quantity, unit_price, status
           ) VALUES ($1, $2, $3, 'Stored half ride', 0.5, 180.00, 'planned')
           RETURNING id"#,
    )
    .bind(Uuid::parse_str(&order_id).unwrap())
    .bind(patient_id)
    .bind(Uuid::parse_str(&ride_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order}");
    let lines = order["leistungen"].as_array().expect("order services");
    assert!(
        lines.iter().any(|line| line["id"] == stored_id.to_string()),
        "{order}"
    );
}
