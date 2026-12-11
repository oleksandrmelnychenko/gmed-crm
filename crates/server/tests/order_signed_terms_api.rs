//! The client's signature of an order covers the terms it was given for (QA
//! C3-01, 2026-10-12): staff changes of the services or the programme period
//! of a signed order need an explicit confirmation that resets the signature,
//! the order keeps the signed version, and an order document made before the
//! last change of the terms no longer records a signature. Synthetic data only
//! (Anna Muster, example.com).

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
        Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
        None => Body::empty(),
    };
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(body)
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

/// `POST /documents/{id}/paper-signature` with the scan of the signed copy.
async fn sign_on_paper(app: &axum::Router, document_id: Uuid, bearer: &str) -> (StatusCode, Value) {
    let boundary = format!("----gmed-boundary-{}", Uuid::new_v4().simple());
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"einzelauftrag-signed.pdf\"\r\nContent-Type: application/pdf\r\n\r\n",
    );
    body.extend_from_slice(b"%PDF-1.4 signed order scan");
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/documents/{document_id}/paper-signature"))
        .header("Authorization", bearer)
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
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn seed_patient(pool: &PgPool, created_by: Uuid) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, email, created_by)
           VALUES ($1, 'Anna', 'Muster', '1985-05-15', 'female', $2, $3)
           RETURNING id"#,
    )
    .bind(format!("P-TERMS-{}", Uuid::new_v4().simple()))
    .bind(format!("anna-{}@example.com", Uuid::new_v4().simple()))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// An Einzelauftrag GMED generated for the order, not signed yet.
async fn seed_order_document(pool: &PgPool, patient_id: Uuid, order_id: Uuid, by: Uuid) -> Uuid {
    let document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
               id, patient_id, order_id, auto_name, original_filename, art, category, status,
               visibility, is_medical, mime_type, generated_template_id, ursprung,
               version_root_document_id, version_number, uploaded_by
           ) VALUES (
               $1, $2, $3, 'Einzelauftrag', 'einzelauftrag.pdf', 'single_order',
               'administrative_single_order', 'draft', 'patient_visible', false,
               'application/pdf', 'single_order', 'template:single_order', $1, 1, $4
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(order_id)
    .bind(by)
    .execute(pool)
    .await
    .unwrap();
    document_id
}

/// A Kostenübernahmeerklärung GMED generated for the order, not signed yet.
async fn seed_cost_coverage_document(
    pool: &PgPool,
    patient_id: Uuid,
    order_id: Uuid,
    by: Uuid,
) -> Uuid {
    let document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
               id, patient_id, order_id, auto_name, original_filename, art, category, status,
               visibility, is_medical, mime_type, generated_template_id, ursprung,
               version_root_document_id, version_number, uploaded_by
           ) VALUES (
               $1, $2, $3, 'Kostenübernahmeerklärung', 'kostenuebernahme.pdf',
               'cost_coverage_declaration', 'finance_cost_coverage', 'draft', 'internal', false,
               'application/pdf', 'cost_coverage_declaration',
               'template:cost_coverage_declaration', $1, 1, $4
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(order_id)
    .bind(by)
    .execute(pool)
    .await
    .unwrap();
    document_id
}

async fn order_signatures(pool: &PgPool, order_id: Uuid) -> (bool, bool) {
    sqlx::query_as("SELECT signed_patient, signed_agency FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn create_order_with_interpreter_hours(
    app: &axum::Router,
    bearer: &str,
    patient_id: Uuid,
) -> Uuid {
    let (status, order) = json_request(
        app,
        "POST",
        "/api/v1/orders",
        bearer,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Kardiologische Abklärung",
            "date_from": "2026-10-25",
            "date_to": "2026-10-30",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    let order_id = Uuid::parse_str(order["id"].as_str().unwrap()).unwrap();
    let (status, line) = add_interpreter_hours(app, bearer, order_id, 3.0, false).await;
    assert_eq!(status, StatusCode::CREATED, "{line}");
    order_id
}

/// 95,00 € per hour at 19 % VAT, upserted by its client reference.
async fn add_interpreter_hours(
    app: &axum::Router,
    bearer: &str,
    order_id: Uuid,
    hours: f64,
    confirm: bool,
) -> (StatusCode, Value) {
    json_request(
        app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        bearer,
        Some(json!({
            "description": "Dolmetscherbetreuung",
            "quantity": hours,
            "unit_price": 95.0,
            "vat_rate": 19.0,
            "client_reference": "terms-test:interpreter",
            "confirm_signature_reset": confirm,
        })),
    )
    .await
}

#[tokio::test]
async fn changing_the_services_of_a_signed_order_needs_a_confirmed_signature_reset() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &ceo, patient_id).await;

    // A version generated before the client signed and one signed on paper.
    let stale_unsigned = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let signed_version = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let (status, signed) = sign_on_paper(&app, signed_version, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));

    let (status, order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order}");
    assert_eq!(order["client_signature"]["signed_total"], "339.15");
    assert_eq!(order["client_signature"]["changes_await_signature"], false);

    // Re-sending the signed terms changes nothing and keeps the signature.
    let (status, replay) = add_interpreter_hours(&app, &ceo, order_id, 3.0, false).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["signature_reset"], false);
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));

    // 3 h → 4 h without the confirmation: refused, nothing written.
    let (status, refused) = add_interpreter_hours(&app, &ceo, order_id, 4.0, false).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "order_signed_terms_change");
    assert_eq!(refused["signed_total_label"], "339,15 €");
    assert_eq!(refused["new_total_label"], "452,20 €");
    // The budget deviation counts GMED's own services (QA 2026-12-08 T1-23).
    assert_eq!(refused["signed_own_total"], "339.15");
    assert_eq!(refused["new_own_total"], "452.2");
    let quantity: rust_decimal::Decimal = sqlx::query_scalar(
        "SELECT quantity FROM order_leistungen WHERE order_id = $1 AND client_reference = 'terms-test:interpreter'",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(quantity, rust_decimal::Decimal::from(3));
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));

    // A new service is refused the same way.
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &ceo,
        Some(json!({
            "description": "Flughafentransfer",
            "quantity": 1.0,
            "unit_price": 120.0,
            "vat_rate": 19.0,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "order_signed_terms_change");
    assert_eq!(refused["new_own_total"], "481.95");

    // A pass-through cost raises the total, not GMED's own services (T1-23).
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &ceo,
        Some(json!({
            "description": "Klinikrechnung (durchlaufender Posten)",
            "quantity": 1.0,
            "unit_price": 500.0,
            "vat_rate": 0.0,
            "is_cost_passthrough": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["new_total_label"], "839,15 €");
    assert_eq!(refused["signed_own_total"], "339.15");
    assert_eq!(refused["new_own_total"], "339.15");

    // Confirmed: the change is saved and the order signatures are reset.
    let (status, changed) = add_interpreter_hours(&app, &ceo, order_id, 4.0, true).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["signature_reset"], true);
    assert_eq!(order_signatures(&pool, order_id).await, (false, false));
    let resets: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'reset_order_client_signature' AND entity_id = $1",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(resets, 1);

    let (status, order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order}");
    assert_eq!(order["signed_patient"], false);
    assert_eq!(order["client_signature"]["signed_total"], "339.15");
    assert_eq!(order["client_signature"]["changes_await_signature"], true);
    assert!(order["client_signature"]["terms_changed_at"].is_string());

    // A further change of an unsigned order needs no confirmation.
    let (status, unsigned_change) = add_interpreter_hours(&app, &ceo, order_id, 5.0, false).await;
    assert_eq!(status, StatusCode::OK, "{unsigned_change}");
    assert_eq!(unsigned_change["signature_reset"], false);
    let (status, _) = add_interpreter_hours(&app, &ceo, order_id, 4.0, false).await;
    assert_eq!(status, StatusCode::OK);

    // The version made before the change shows the old terms: it cannot be
    // signed any more; a version made now can.
    let (status, outdated) = sign_on_paper(&app, stale_unsigned, &ceo).await;
    assert_eq!(status, StatusCode::CONFLICT, "{outdated}");
    assert_eq!(outdated["error"], "order_document_outdated");
    assert_eq!(order_signatures(&pool, order_id).await, (false, false));

    let current = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let (status, signed_again) = sign_on_paper(&app, current, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed_again}");
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));
    let (status, order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order}");
    assert_eq!(order["client_signature"]["signed_total"], "452.2");
    assert_eq!(order["client_signature"]["changes_await_signature"], false);
}

/// A service added to a signed order keeps the signature only in execution
/// or closure; earlier the request says so with its own code instead of the
/// reset question (QA 2026-12-08, T1-06).
#[tokio::test]
async fn keeping_the_signature_for_an_added_service_names_the_phase_rule() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &ceo, patient_id).await;
    let document = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let (status, signed) = sign_on_paper(&app, document, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));
    let path = format!("/api/v1/orders/{order_id}/leistungen");
    let body = json!({
        "description": "Flughafentransfer",
        "quantity": 1.0,
        "unit_price": 120.0,
        "vat_rate": 19.0,
        "keep_signature": true,
    });
    let count_sql = "SELECT count(*) FROM order_leistungen WHERE order_id = $1";

    sqlx::query("UPDATE orders SET phase = 'intake' WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, refused) = json_request(&app, "POST", &path, &ceo, Some(body.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "order_keep_signature_phase", "{refused}");
    let services: i64 = sqlx::query_scalar(count_sql)
        .bind(order_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(services, 1);
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));

    sqlx::query("UPDATE orders SET phase = 'execution' WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, added) = json_request(&app, "POST", &path, &ceo, Some(body)).await;
    assert!(status.is_success(), "{status} {added}");
    let services: i64 = sqlx::query_scalar(count_sql)
        .bind(order_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(services, 2);
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));
}

/// Owner decision 2026-11-12 (QA L11): the KÜE says GMED confirms the
/// Einzelauftrag only once the signed Kostenübernahmeerklärung is there. The
/// paper scan of the Einzelauftrag records the client's signature; GMED's
/// waits (also by hand) until the KÜE of the order is signed.
#[tokio::test]
async fn gmed_signs_the_single_order_only_after_the_cost_coverage_declaration() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &ceo, patient_id).await;
    let coverage = seed_cost_coverage_document(&pool, patient_id, order_id, admin_id).await;
    let single_order = seed_order_document(&pool, patient_id, order_id, admin_id).await;

    let (status, signed) = sign_on_paper(&app, single_order, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    assert_eq!(order_signatures(&pool, order_id).await, (true, false));

    // Not by hand either while the KÜE is unsigned.
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/commercial-basis"),
        &ceo,
        Some(json!({ "signed_agency": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(
        refused["error"],
        "order_agency_signature_waits_for_cost_coverage"
    );
    assert_eq!(order_signatures(&pool, order_id).await, (true, false));

    // The signed KÜE releases GMED's signature.
    let (status, signed) = sign_on_paper(&app, coverage, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));
    let released: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'document_paper_signature_recorded'
           AND context ->> 'order_id' = $1::text
           AND context ->> 'order_agency_signature_after_cost_coverage' = 'true'",
    )
    .bind(order_id.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(released, 1);

    // Without a KÜE in the order nothing waits. A fresh patient's first
    // order, as in the other tests: a further order of the same patient
    // needs the complete paperwork of a repeat order.
    let other_patient = seed_patient(&pool, admin_id).await;
    let other_order = create_order_with_interpreter_hours(&app, &ceo, other_patient).await;
    let document = seed_order_document(&pool, other_patient, other_order, admin_id).await;
    let (status, signed) = sign_on_paper(&app, document, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    assert_eq!(order_signatures(&pool, other_order).await, (true, true));
}

#[tokio::test]
async fn moving_the_period_of_a_signed_order_needs_a_confirmed_signature_reset() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &ceo, patient_id).await;
    let document = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let (status, signed) = sign_on_paper(&app, document, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");

    // Other commercial fields (the needs text) keep the signature.
    let (status, unchanged) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/commercial-basis"),
        &ceo,
        Some(json!({ "needs_description": "Kardiologische Abklärung, Rückfragen per E-Mail" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unchanged}");
    assert_eq!(unchanged["signed_patient"], true);
    assert_eq!(unchanged["signature_reset"], false);

    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/commercial-basis"),
        &ceo,
        Some(json!({ "date_from": "2026-10-21", "date_to": "2026-10-25" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "order_signed_terms_change");
    let period: (Option<chrono::NaiveDate>, Option<chrono::NaiveDate>) =
        sqlx::query_as("SELECT date_from, date_to FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        period,
        (
            chrono::NaiveDate::from_ymd_opt(2026, 10, 25),
            chrono::NaiveDate::from_ymd_opt(2026, 10, 30)
        )
    );

    let (status, moved) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/commercial-basis"),
        &ceo,
        Some(json!({
            "date_from": "2026-10-21",
            "date_to": "2026-10-25",
            "confirm_signature_reset": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["signature_reset"], true);
    assert_eq!(moved["signed_patient"], false);
    assert_eq!(moved["date_from"], "2026-10-21");
    assert_eq!(order_signatures(&pool, order_id).await, (false, false));
}

/// A service line that stays or goes next to the interpreter hours.
async fn add_transfer(app: &axum::Router, bearer: &str, order_id: Uuid) -> Uuid {
    let (status, line) = json_request(
        app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        bearer,
        Some(json!({
            "description": "Flughafentransfer",
            "quantity": 1.0,
            "unit_price": 100.0,
            "vat_rate": 19.0,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{line}");
    Uuid::parse_str(line["id"].as_str().unwrap()).unwrap()
}

/// QA 2026-10-31: `order_client_terms` drops cancelled lines, so a line
/// cancelled in the order workspace changes what the client signed.
#[tokio::test]
async fn cancelling_a_service_of_a_signed_order_needs_a_confirmed_signature_reset() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &ceo, patient_id).await;
    let transfer = add_transfer(&app, &ceo, order_id).await;
    let document = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let (status, signed) = sign_on_paper(&app, document, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));

    let path = format!("/api/v1/orders/{order_id}/leistungen/{transfer}/cancel");
    let (status, refused) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "reason": "Transfer entfällt" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "order_signed_terms_change");
    assert_eq!(refused["signed_total_label"], "458,15 €");
    assert_eq!(refused["new_total_label"], "339,15 €");
    let line_status: String =
        sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = $1")
            .bind(transfer)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(line_status, "planned");
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));

    let (status, cancelled) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "reason": "Transfer entfällt", "confirm_signature_reset": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(cancelled["signature_reset"], true);
    assert_eq!(order_signatures(&pool, order_id).await, (false, false));
    let resets: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'reset_order_client_signature' AND entity_id = $1",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(resets, 1);

    // Nothing is signed any more: the next line goes without a confirmation.
    let hours: Uuid = sqlx::query_scalar(
        "SELECT id FROM order_leistungen WHERE order_id = $1 AND client_reference = 'terms-test:interpreter'",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, next) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{hours}/cancel"),
        &ceo,
        Some(json!({ "reason": "Termin entfällt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{next}");
    assert_eq!(next["signature_reset"], false);
}

/// QA 2026-10-31: the guard read a stored total that service lines did not
/// update, and after a cancelled line every new quote failed with no way to
/// change the prepayment from the order workspace.
/// R3-3: a line that actuals added on top of the signed terms goes again: the
/// terms are the signed ones, nothing to confirm and no reset.
#[tokio::test]
async fn removing_a_line_added_by_actuals_keeps_the_signature() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &bearer, patient_id).await;
    let document_id = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let (status, signed) = sign_on_paper(&app, document_id, &bearer).await;
    assert_eq!(status, StatusCode::OK, "{signed:?}");

    let added: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
               status, delivered_at
           ) VALUES ($1, $2, 'Organisation', 1, 550, 'EUR', 0, 'delivered', now())
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{added}/cancel"),
        &bearer,
        Some(json!({ "reason": "Doppelt erfasst" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert!(order_signatures(&pool, order_id).await.0);
}

/// QA 2026-11-30 D-5: an order signed without a recorded version (signed
/// before the rule) takes the terms before the change as the signed ones —
/// but not the lines billing actuals added since the signature: the client
/// never signed an approved interpreter report or a completed visit.
#[tokio::test]
async fn a_legacy_signed_order_never_counts_actuals_as_signed() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &bearer, patient_id).await;
    sqlx::query(
        r#"UPDATE orders
           SET signed_patient = true, signed_agency = true,
               signed_at = now() - interval '1 hour', client_signed_terms = NULL
           WHERE id = $1"#,
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    // A completed visit's line, added by actuals after the signature:
    // 1,5 h × 95 € + 19 % = 169,58 €.
    let visit: Uuid = sqlx::query_scalar(
        r#"INSERT INTO appointments (patient_id, order_id, appointment_type, title, date,
                                     status, created_by)
           VALUES ($1, $2, 'medical', 'Kontrolle', CURRENT_DATE - 1, 'completed', $3)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let actual: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
               status, delivered_at, source_medical_appointment_id
           ) VALUES ($1, $2, 'Dolmetscher laut Bericht', 1.5, 95, 'EUR', 19,
                     'delivered', now(), $3)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(visit)
    .fetch_one(&pool)
    .await
    .unwrap();

    let transfer = json!({
        "description": "Flughafentransfer",
        "quantity": 1.0,
        "unit_price": 120.0,
        "vat_rate": 19.0,
    });
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &bearer,
        Some(transfer.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["signed_total_label"], "339,15 €", "{refused}");

    let mut confirmed = transfer;
    confirmed["confirm_signature_reset"] = json!(true);
    let (status, changed) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen"),
        &bearer,
        Some(confirmed),
    )
    .await;
    assert!(status.is_success(), "{changed}");
    let recorded: Value =
        sqlx::query_scalar("SELECT client_signed_terms FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        recorded["total_gross"]
            .to_string()
            .parse::<rust_decimal::Decimal>()
            .unwrap(),
        rust_decimal::Decimal::new(33915, 2),
        "{recorded}"
    );
    assert!(
        !recorded["lines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|line| line["id"] == json!(actual.to_string())),
        "{recorded}"
    );
    let (status, budget) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}/budget"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{budget}");
    assert_eq!(
        budget["contract_own_services_gross"]
            .as_str()
            .unwrap()
            .parse::<rust_decimal::Decimal>()
            .unwrap(),
        rust_decimal::Decimal::new(33915, 2),
        "{budget}"
    );
}

#[tokio::test]
async fn the_prepayment_is_measured_against_the_services_and_can_be_adjusted() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &ceo, patient_id).await;
    let transfer = add_transfer(&app, &ceo, order_id).await;
    let stored_total = || async {
        sqlx::query_scalar::<_, Option<rust_decimal::Decimal>>(
            "SELECT total_estimated FROM orders WHERE id = $1",
        )
        .bind(order_id)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    assert_eq!(
        stored_total().await,
        Some(rust_decimal::Decimal::new(45815, 2))
    );

    let path = format!("/api/v1/orders/{order_id}/commercial-basis");
    let (status, refused) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "prepayment_required": true, "prepayment_amount": "458.16" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "prepayment_exceeds_order_total");
    assert_eq!(refused["order_total_label"], "458,15 €");
    let (status, saved) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "prepayment_required": true, "prepayment_amount": "458.15" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    // The cancelled line takes the total below the prepayment.
    let (status, cancelled) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{transfer}/cancel"),
        &ceo,
        Some(json!({ "reason": "Transfer entfällt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert_eq!(
        stored_total().await,
        Some(rust_decimal::Decimal::new(33915, 2))
    );
    let (status, order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order}");
    assert_eq!(order["prepayment_required"], true);
    assert_eq!(order["prepayment_amount"], "458.15");
    assert_eq!(order["total_estimated"], "339.15");

    // No new quote until the prepayment is adjusted; other saves go on.
    let quotes = format!("/api/v1/orders/{order_id}/quotes");
    let (status, refused) = json_request(&app, "POST", &quotes, &ceo, Some(json!({}))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "prepayment_exceeds_quote_total");
    let (status, unrelated) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "needs_description": "Kardiologische Kontrolle" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unrelated}");
    let (status, adjusted) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "prepayment_amount": "300.00" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{adjusted}");
    let (status, quote) = json_request(&app, "POST", &quotes, &ceo, Some(json!({}))).await;
    assert!(status.is_success(), "{quote}");
}

/// QA 2026-10-31, owner rule: the signed terms are the services, the programme
/// period, the prepayment and the gross total.
#[tokio::test]
async fn changing_the_prepayment_of_a_signed_order_needs_a_confirmed_signature_reset() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &ceo, patient_id).await;
    let path = format!("/api/v1/orders/{order_id}/commercial-basis");
    let (status, saved) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "prepayment_required": true, "prepayment_amount": "100.00" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let document = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let (status, signed) = sign_on_paper(&app, document, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");

    // The same amount again changes nothing.
    let (status, unchanged) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "prepayment_required": true, "prepayment_amount": "100" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unchanged}");
    assert_eq!(unchanged["signature_reset"], false);

    let change = json!({ "prepayment_amount": "150.00" });
    let (status, refused) = json_request(&app, "POST", &path, &ceo, Some(change)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "order_signed_terms_change");
    assert_eq!(refused["signed_total_label"], "339,15 €");
    assert_eq!(refused["new_total_label"], "339,15 €");
    // Equal totals: the refusal names what changed (QA 2026-11-01, R3-4).
    assert_eq!(refused["changed_terms"], json!(["prepayment"]));
    assert_eq!(refused["signed_prepayment_label"], "100,00 €");
    assert_eq!(refused["new_prepayment_label"], "150,00 €");
    let amount: Option<rust_decimal::Decimal> =
        sqlx::query_scalar("SELECT prepayment_amount FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(amount, Some(rust_decimal::Decimal::from(100)));
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));

    // Dropping the prepayment is a change of the terms as well.
    let (status, reset) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "prepayment_required": false, "confirm_signature_reset": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reset}");
    assert_eq!(reset["signature_reset"], true);
    assert_eq!(order_signatures(&pool, order_id).await, (false, false));
    let source: String = sqlx::query_scalar(
        "SELECT context ->> 'source' FROM audit_log WHERE action = 'reset_order_client_signature' AND entity_id = $1",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(source, "order_commercial_basis");
}

/// QA 2026-12-08, T1-11: adding an operational service to a signed order in
/// execution with `keep_signature: true` («Добавить без сброса подписи») keeps
/// `process_gates.estimate_outdated` null while a regular commercial edit or
/// upward update clears the flag and triggers `estimate_outdated`.
#[tokio::test]
async fn adding_service_keeping_signature_does_not_mark_accepted_estimate_outdated() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &ceo, patient_id).await;

    // Create and accept the order's quote, then sign the Einzelauftrag and enter execution.
    let (status, quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &ceo,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{quote}");
    let quote_id = quote["id"].as_str().unwrap();
    // An estimate is accepted by its signature (owner 2026-11-11).
    support::seed_signed_order_estimate(&pool, order_id).await;
    let (status, accepted) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/status"),
        &ceo,
        Some(json!({ "status": "accepted" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");

    let document = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let (status, signed) = sign_on_paper(&app, document, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    sqlx::query("UPDATE orders SET phase = 'execution' WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();

    // Operational addition with keep_signature=true: stamped and stays out of estimate_outdated.
    let path = format!("/api/v1/orders/{order_id}/leistungen");
    let (status, added) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({
            "description": "Flughafentransfer",
            "quantity": 1.0,
            "unit_price": 120.0,
            "vat_rate": 19.0,
            "client_reference": "t1-11-keep-transfer",
            "keep_signature": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    assert_eq!(added["signature_reset"], false);
    let added_id = Uuid::parse_str(added["id"].as_str().unwrap()).unwrap();
    let stamped: bool = sqlx::query_scalar(
        "SELECT added_keeping_signature_at IS NOT NULL FROM order_leistungen WHERE id = $1",
    )
    .bind(added_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(stamped);

    let (status, order) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order}");
    assert!(
        order["process_gates"]["estimate_outdated"].is_null(),
        "keep_signature addition must not trigger estimate_outdated: {}",
        order["process_gates"]
    );

    // A commercial update on that line with confirm_signature_reset clears the flag
    // and marks the accepted estimate outdated.
    let (status, updated) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({
            "description": "Flughafentransfer",
            "quantity": 2.0,
            "unit_price": 120.0,
            "vat_rate": 19.0,
            "client_reference": "t1-11-keep-transfer",
            "confirm_signature_reset": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let cleared: bool = sqlx::query_scalar(
        "SELECT added_keeping_signature_at IS NULL FROM order_leistungen WHERE id = $1",
    )
    .bind(added_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(cleared);

    let (status, order_after) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order_after}");
    assert_eq!(
        order_after["process_gates"]["estimate_outdated"]["reasons"],
        json!(["lines"]),
        "{}",
        order_after["process_gates"]
    );
}

/// An approved interpreter report's line of `hours` × 95 € on the order, the
/// way report approval bills it (synthetic visit and report).
async fn add_report_line(
    pool: &PgPool,
    patient_id: Uuid,
    order_id: Uuid,
    by: Uuid,
    line_id: Uuid,
    hours: f64,
) -> Uuid {
    let appointment_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO appointments (patient_id, order_id, appointment_type, title, date,
                                     status, created_by, interpreter_id)
           VALUES ($1, $2, 'internal', 'Visite', CURRENT_DATE - 1, 'completed', $3, $3)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(by)
    .fetch_one(pool)
    .await
    .unwrap();
    let report_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO interpreter_reports (appointment_id, interpreter_id, hours, report_text,
                                            approval_status, approved_by, approved_at)
           VALUES ($1, $2, $3, 'Synthetischer Bericht', 'approved', $2, now())
           RETURNING id"#,
    )
    .bind(appointment_id)
    .bind(by)
    .bind(rust_decimal::Decimal::try_from(hours).unwrap())
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO order_leistungen (
               id, order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
               status, delivered_at, approved_at, service_date, source_interpreter_report_id
           ) VALUES ($1, $2, $3, 'Dolmetscherbetreuung', $4, 95, 'EUR', 19,
                     'approved', now(), now(), CURRENT_DATE - 1, $5)"#,
    )
    .bind(line_id)
    .bind(order_id)
    .bind(patient_id)
    .bind(rust_decimal::Decimal::try_from(hours).unwrap())
    .bind(report_id)
    .execute(pool)
    .await
    .unwrap();
    line_id
}

/// The Einzelauftrag versions of the order are current for its terms
/// (`document_terms_current`): none shows «Veraltet».
async fn documents_current(pool: &PgPool, order_id: Uuid) -> bool {
    sqlx::query_scalar(
        r#"SELECT COALESCE(bool_and(document_terms_current(d.id)), true)
           FROM documents d
           WHERE d.order_id = $1 AND d.generated_template_id = 'single_order'"#,
    )
    .bind(order_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// When the order last recorded a change of its terms.
async fn terms_changed_at(pool: &PgPool, order_id: Uuid) -> Option<chrono::DateTime<chrono::Utc>> {
    sqlx::query_scalar("SELECT client_terms_changed_at FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn audit_count(pool: &PgPool, action: &str, order_id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1 AND entity_id = $2")
        .bind(action)
        .bind(order_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// PROD 2026-12-10 (A-20261207-0020): on a signed order whose planned hours
/// were partly delivered (a split), the storno of a wrongly billed interpreter
/// report line asked to reset the signature and outdated the order documents.
/// A billing actual's storno, discount or delivered split keeps both; only a
/// planned service the client signed still needs the confirmed reset, and its
/// refusal names the real new total.
#[tokio::test]
async fn a_billing_actual_storno_keeps_the_signature_and_a_planned_cancel_still_asks() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &ceo, patient_id).await;
    let transfer = add_transfer(&app, &ceo, order_id).await;
    let document = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let (status, signed) = sign_on_paper(&app, document, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));
    assert!(documents_current(&pool, order_id).await);
    let baseline = terms_changed_at(&pool, order_id).await;
    let hours: Uuid = sqlx::query_scalar(
        "SELECT id FROM order_leistungen WHERE order_id = $1 AND client_reference = 'terms-test:interpreter'",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 1 h of the 3 planned delivered yesterday: the plan keeps 2 h.
    let yesterday = gmed_server::app_time::today() - chrono::Duration::days(1);
    let (status, delivered) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{hours}/deliver"),
        &ceo,
        Some(json!({ "deliveries": [{ "service_date": yesterday.to_string(), "quantity": "1" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{delivered}");
    let delivered_hour: Uuid =
        sqlx::query_scalar("SELECT id FROM order_leistungen WHERE split_from_leistung_id = $1")
            .bind(hours)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));
    assert!(documents_current(&pool, order_id).await);
    assert_eq!(terms_changed_at(&pool, order_id).await, baseline);

    // The wrongly billed report line goes without a question.
    let report_line =
        add_report_line(&pool, patient_id, order_id, admin_id, Uuid::new_v4(), 3.5).await;
    let (status, cancelled) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{report_line}/cancel"),
        &ceo,
        Some(json!({ "reason": "Falscher Stundensatz" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(cancelled["signature_reset"], false);
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));
    assert!(documents_current(&pool, order_id).await);
    assert_eq!(terms_changed_at(&pool, order_id).await, baseline);
    assert_eq!(
        audit_count(
            &pool,
            "keep_order_client_signature_on_service_cancellation",
            order_id
        )
        .await,
        1
    );

    // Billing work on the delivered hour: a discount, then its storno.
    let (status, discounted) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{delivered_hour}/terms"),
        &ceo,
        Some(json!({ "discount_percent": 10 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{discounted}");
    let (status, cancelled) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{delivered_hour}/cancel"),
        &ceo,
        Some(json!({ "reason": "Doppelt erfasst" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert_eq!(cancelled["signature_reset"], false);
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));
    assert!(documents_current(&pool, order_id).await);
    assert_eq!(terms_changed_at(&pool, order_id).await, baseline);
    assert_eq!(
        audit_count(&pool, "reset_order_client_signature", order_id).await,
        0
    );

    // A planned service the client signed: 409 with the signed and the real
    // new total (2 h × 95 € + 19 % left).
    let path = format!("/api/v1/orders/{order_id}/leistungen/{transfer}/cancel");
    let (status, refused) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "reason": "Transfer entfällt" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "order_signed_terms_change");
    assert_eq!(refused["signed_total_label"], "458,15 €", "{refused}");
    assert_eq!(refused["new_total_label"], "226,10 €", "{refused}");
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));
    let (status, cancelled) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "reason": "Transfer entfällt", "confirm_signature_reset": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert_eq!(cancelled["signature_reset"], true);
    assert_eq!(order_signatures(&pool, order_id).await, (false, false));
    assert!(!documents_current(&pool, order_id).await);
}

const SIGNATURE_REPAIR: &str = include_str!(
    "../../../migrations/20261210210000_restore_signature_after_report_line_storno.sql"
);

/// The 2026-12-10 repair, run against a synthetic order in the state PROD
/// left: signed, a report line cancelled with the confirmed reset. The file
/// is scoped to the PROD order, its line and day; the test points it at the
/// synthetic ones.
#[tokio::test]
async fn the_signature_repair_restores_an_order_reset_by_a_report_line_storno() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &ceo, patient_id).await;
    let document = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let (status, signed) = sign_on_paper(&app, document, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    let (signed_patient_at, signed_agency_at, signed_terms): (
        chrono::DateTime<chrono::Utc>,
        chrono::DateTime<chrono::Utc>,
        Value,
    ) = sqlx::query_as(
        "SELECT signed_patient_at, signed_agency_at, client_signed_terms FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let line_id = Uuid::new_v4();
    add_report_line(&pool, patient_id, order_id, admin_id, line_id, 3.5).await;

    // What the old code did: the line cancelled, the signatures reset.
    let previous_terms: Value = sqlx::query_scalar("SELECT order_client_terms($1)")
        .bind(order_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE order_leistungen SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2, cancellation_reason = 'Falscher Satz' WHERE id = $1",
    )
    .bind(line_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let new_terms: Value = sqlx::query_scalar("SELECT order_client_terms($1)")
        .bind(order_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        r#"UPDATE orders
           SET signed_patient = false, signed_agency = false, signed_patient_at = NULL,
               signed_agency_at = NULL, signed_at = NULL, client_terms_changed_at = now()
           WHERE id = $1"#,
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO audit_log (user_id, action, entity_type, entity_id, context)
           VALUES ($1, 'reset_order_client_signature', 'order', $2,
                   jsonb_build_object('source', 'order_service_cancellation',
                                      'reason', 'terms_changed',
                                      'signed_terms', $3::jsonb,
                                      'previous_terms', $4::jsonb,
                                      'new_terms', $5::jsonb))"#,
    )
    .bind(admin_id)
    .bind(order_id)
    .bind(&signed_terms)
    .bind(&previous_terms)
    .bind(&new_terms)
    .execute(&pool)
    .await
    .unwrap();
    assert!(!documents_current(&pool, order_id).await);

    let today_berlin: chrono::NaiveDate =
        sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Europe/Berlin')::date")
            .fetch_one(&pool)
            .await
            .unwrap();
    let repair = SIGNATURE_REPAIR
        .replace(
            "2a38455a-e0ce-42e2-9c69-4ca9ec64a0f1",
            &order_id.to_string(),
        )
        .replace("'2b80c68f'", &format!("'{}'", &line_id.to_string()[..8]))
        .replace("DATE '2026-12-10'", &format!("DATE '{today_berlin}'"));
    assert_ne!(repair, SIGNATURE_REPAIR);
    sqlx::raw_sql(sqlx::AssertSqlSafe(repair.clone()))
        .execute(&pool)
        .await
        .unwrap();
    // Idempotent: a second run changes nothing.
    sqlx::raw_sql(sqlx::AssertSqlSafe(repair))
        .execute(&pool)
        .await
        .unwrap();

    type Time = Option<chrono::DateTime<chrono::Utc>>;
    let (patient, agency, patient_at, agency_at, changed_at): (bool, bool, Time, Time, Time) =
        sqlx::query_as(
            r#"SELECT signed_patient, signed_agency, signed_patient_at, signed_agency_at,
                  client_terms_changed_at
           FROM orders WHERE id = $1"#,
        )
        .bind(order_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(patient && agency);
    let micros = |value: chrono::DateTime<chrono::Utc>| value.timestamp_micros();
    assert_eq!(patient_at.map(micros), Some(micros(signed_patient_at)));
    let agency_at = agency_at.unwrap();
    assert!(
        agency_at >= signed_agency_at - chrono::Duration::seconds(5)
            && agency_at <= signed_agency_at + chrono::Duration::seconds(5),
        "{agency_at} vs {signed_agency_at}"
    );
    assert!(changed_at.is_some());
    let current: bool = sqlx::query_scalar(
        r#"SELECT bool_and(document_terms_current(d.id))
           FROM documents d
           WHERE d.order_id = $1 AND d.generated_template_id = 'single_order'"#,
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(current);
    assert_eq!(
        audit_count(&pool, "restore_order_client_signature", order_id).await,
        1
    );
}

/// A released invoice of the order billing `lines` (each 1 × the net given,
/// 19 % VAT, exact in cents) and marking them invoiced, as a release does.
async fn seed_sent_invoice(
    pool: &PgPool,
    patient_id: Uuid,
    order_id: Uuid,
    by: Uuid,
    lines: &[(Uuid, &str, rust_decimal::Decimal)],
) -> Uuid {
    let net: rust_decimal::Decimal = lines.iter().map(|line| line.2).sum();
    let vat = net * rust_decimal::Decimal::new(19, 2);
    let items: Vec<Value> = lines
        .iter()
        .map(|(id, description, line_net)| {
            let line_vat = *line_net * rust_decimal::Decimal::new(19, 2);
            json!({
                "description": description,
                "quantity": "1", "unit_price": line_net.to_string(), "vat_rate": "19",
                "line_net": line_net.to_string(), "line_vat": line_vat.to_string(),
                "line_gross": (*line_net + line_vat).to_string(),
                // As a final invoice bills a delivered service straight from
                // the order line: its Storno returns the line to `approved`.
                "source": "final_order_service",
                "source_order_leistung_id": id,
            })
        })
        .collect();
    let invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status, issued_at, due_date,
               total_net, total_vat, total_gross, paid_amount, line_items, portal_visible,
               hide_amounts_from_patient, created_by
           ) VALUES ($1, $2, $3, 'interim', 'sent', now(), CURRENT_DATE + 14,
                     $4, $5, $4 + $5, 0, $6, true, false, $7)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-TERMS-{}", Uuid::new_v4().simple()))
    .bind(net)
    .bind(vat)
    .bind(Value::Array(items))
    .bind(by)
    .fetch_one(pool)
    .await
    .unwrap();
    let ids: Vec<Uuid> = lines.iter().map(|line| line.0).collect();
    sqlx::query(
        "UPDATE order_leistungen SET status = 'invoiced', approved_at = COALESCE(approved_at, now()) WHERE id = ANY($1)",
    )
    .bind(&ids)
    .execute(pool)
    .await
    .unwrap();
    invoice_id
}

/// Both order signatures stand, the order documents are current and the terms
/// were not changed since `baseline`.
async fn signature_kept(
    pool: &PgPool,
    order_id: Uuid,
    baseline: Option<chrono::DateTime<chrono::Utc>>,
) {
    assert_eq!(order_signatures(pool, order_id).await, (true, true));
    assert!(documents_current(pool, order_id).await);
    assert_eq!(terms_changed_at(pool, order_id).await, baseline);
    assert_eq!(
        audit_count(pool, "reset_order_client_signature", order_id).await,
        0
    );
}

/// QA 2026-12-11 (browser round on the signed-order rule): billing work after
/// the client signed — the storno of an invoiced line with its credit note, a
/// credit note on the invoice and its reversal, the Storno of another invoice
/// — keeps the client's and GMED's signatures and the order documents; only
/// a planned service still asks, with the real change in the refusal.
#[tokio::test]
async fn credit_notes_and_invoice_storno_keep_the_signature() {
    let Some((app, pool, admin_id, ceo)) = test_context().await else {
        return;
    };
    let patient_id = seed_patient(&pool, admin_id).await;
    let order_id = create_order_with_interpreter_hours(&app, &ceo, patient_id).await;
    let transfer = add_transfer(&app, &ceo, order_id).await;
    let document = seed_order_document(&pool, patient_id, order_id, admin_id).await;
    let (status, signed) = sign_on_paper(&app, document, &ceo).await;
    assert_eq!(status, StatusCode::OK, "{signed}");
    assert_eq!(order_signatures(&pool, order_id).await, (true, true));
    let baseline = terms_changed_at(&pool, order_id).await;
    let hours: Uuid = sqlx::query_scalar(
        "SELECT id FROM order_leistungen WHERE order_id = $1 AND client_reference = 'terms-test:interpreter'",
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // The transfer and 1 h of the 3 planned hours are delivered and invoiced.
    let yesterday = gmed_server::app_time::today() - chrono::Duration::days(1);
    for (line, quantity) in [(transfer, "1"), (hours, "1")] {
        let (status, delivered) = json_request(
            &app,
            "POST",
            &format!("/api/v1/orders/{order_id}/leistungen/{line}/deliver"),
            &ceo,
            Some(json!({ "deliveries": [{ "service_date": yesterday.to_string(), "quantity": quantity }] })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{delivered}");
    }
    // The delivery splits the line: the delivered hour and the planned rest.
    let hour_line = |status: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                r#"SELECT id FROM order_leistungen
                   WHERE order_id = $1 AND description = 'Dolmetscherbetreuung' AND status = $2"#,
            )
            .bind(order_id)
            .bind(status)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let delivered_hour = hour_line("delivered").await;
    let planned_hours = hour_line("planned").await;
    let first = seed_sent_invoice(
        &pool,
        patient_id,
        order_id,
        admin_id,
        &[(
            transfer,
            "Flughafentransfer",
            rust_decimal::Decimal::new(100, 0),
        )],
    )
    .await;
    let second = seed_sent_invoice(
        &pool,
        patient_id,
        order_id,
        admin_id,
        &[(
            delivered_hour,
            "Dolmetscherbetreuung",
            rust_decimal::Decimal::new(95, 0),
        )],
    )
    .await;
    signature_kept(&pool, order_id, baseline).await;

    // A credit note on the first invoice and its reversal.
    let (status, credited) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{first}/credit-notes"),
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": 20,
            "reason": "Kulanz Wartezeit",
            "issued_on": gmed_server::app_time::today().to_string(),
            "portal_visible": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{credited}");
    let credit_id = credited["credit_note_transaction_id"]
        .as_str()
        .unwrap()
        .to_string();
    signature_kept(&pool, order_id, baseline).await;
    let (status, reversed) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{first}/credit-notes/{credit_id}/reversal"),
        &ceo,
        Some(json!({ "reason": "Gutschrift irrtümlich" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reversed}");
    signature_kept(&pool, order_id, baseline).await;

    // The storno of the invoiced transfer issues its credit note.
    let (status, cancelled) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{transfer}/cancel"),
        &ceo,
        Some(json!({ "reason": "Transfer doppelt berechnet", "issue_credit_note": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(cancelled["signature_reset"], false);
    assert_eq!(
        cancelled["credit_notes"].as_array().map(Vec::len),
        Some(1),
        "{cancelled}"
    );
    signature_kept(&pool, order_id, baseline).await;
    assert_eq!(
        audit_count(
            &pool,
            "keep_order_client_signature_on_service_cancellation",
            order_id
        )
        .await,
        1
    );

    // The Storno of the second invoice.
    let (status, storno) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{second}/status"),
        &ceo,
        Some(json!({ "status": "cancelled", "reason": "Rechnung fehlerhaft" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{storno}");
    assert_eq!(storno["status"], "cancelled");
    signature_kept(&pool, order_id, baseline).await;

    // The 2 h still planned: the refusal names the real new total (no
    // «0,00 €»): the delivered hour stays, 95 € + 19 %. Confirmed, only the
    // planned hours go; the delivered hour split from them stays approved.
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{planned_hours}/cancel"),
        &ceo,
        Some(json!({ "reason": "Dolmetscher entfällt" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "order_signed_terms_change", "{refused}");
    assert_eq!(refused["new_total_label"], "113,05 €", "{refused}");
    assert_ne!(refused["signed_total_label"], "0,00 €", "{refused}");
    signature_kept(&pool, order_id, baseline).await;
    let (status, cancelled) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/leistungen/{planned_hours}/cancel"),
        &ceo,
        Some(json!({ "reason": "Dolmetscher entfällt", "confirm_signature_reset": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert_eq!(cancelled["signature_reset"], true, "{cancelled}");
    assert_eq!(
        cancelled["cancelled_split_rests"].as_array().map(Vec::len),
        Some(0),
        "{cancelled}"
    );
    let delivered_status: String =
        sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = $1")
            .bind(delivered_hour)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(delivered_status, "approved");
    assert_eq!(order_signatures(&pool, order_id).await, (false, false));
}
