use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::audit;
use gmed_server::auth::jwt;
use gmed_server::settings::{SettingsCache, TokenSettings};
use gmed_server::state::AppState;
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

async fn binary_request(
    app: &axum::Router,
    method: &str,
    path: &str,
    bearer: &str,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .body(Body::empty())
        .unwrap();

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = axum::body::to_bytes(resp.into_body(), 10 * 1024 * 1024)
        .await
        .unwrap()
        .to_vec();
    (status, headers, bytes)
}

fn unique_tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

fn auth_header_for(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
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
        // A full postal address: an invoice is released only with one
        // (§ 14 Abs. 4 Nr. 1 UStG).
        r#"INSERT INTO patients (
                patient_id, first_name, last_name, birth_date, gender, created_by,
                address_street, address_zip, address_city, address_country
           ) VALUES (
                $1, $2, $3, '1990-01-01', 'diverse', $4,
                'Teststraße 1', '10115', 'Berlin', 'Deutschland'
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

async fn seed_order_with_process_gates(
    pool: &PgPool,
    patient_id: Uuid,
    created_by: Uuid,
    tag: &str,
    _billing_release_status: &str,
    _package_coverage_status: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
           VALUES ($1, $2, 'execution', 'active', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn set_order_process_gates(
    pool: &PgPool,
    order_id: Uuid,
    actor_id: Uuid,
    // The billing release is gone (owner decision 2026-10-05); callers still
    // name the former value.
    _billing_release_status: &str,
    package_coverage_status: &str,
) {
    sqlx::query(
        r#"UPDATE orders
           SET package_coverage_status = $3,
               package_coverage_note = 'test package gate',
               package_coverage_decided_by = $2,
               package_coverage_decided_at = now()
           WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(actor_id)
    .bind(package_coverage_status)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_order(pool: &PgPool, patient_id: Uuid, created_by: Uuid, tag: &str) -> Uuid {
    let order_id =
        seed_order_with_process_gates(pool, patient_id, created_by, tag, "granted", "not_covered")
            .await;
    set_order_process_gates(pool, order_id, created_by, "granted", "not_covered").await;
    order_id
}

async fn seed_order_leistung(
    pool: &PgPool,
    order_id: Uuid,
    description: &str,
    unit_price: f64,
    status: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, vat_rate, status
           ) VALUES (
                $1, $2, 1, $3, 19, $4
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(description)
    .bind(unit_price)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_order_leistung_finance(
    pool: &PgPool,
    order_id: Uuid,
    description: &str,
    unit_price: f64,
    vat_rate: f64,
    is_cost_passthrough: bool,
    status: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, vat_rate, is_cost_passthrough, status
           ) VALUES (
                $1, $2, 1, $3, $4, $5, $6
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(description)
    .bind(unit_price)
    .bind(vat_rate)
    .bind(is_cost_passthrough)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_supporting_document(
    pool: &PgPool,
    document_id: Uuid,
    patient_id: Uuid,
    order_id: Uuid,
    uploaded_by: Uuid,
    auto_name: &str,
    original_filename: &str,
) {
    sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, order_id, auto_name, original_filename, art, category,
                status, visibility, is_medical, version_root_document_id, version_number, uploaded_by
           ) VALUES (
                $1, $2, $3, $4, $5, 'receipt', 'payment',
                'active', 'released_internal', false, $1, 1, $6
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(order_id)
    .bind(auto_name)
    .bind(original_filename)
    .bind(uploaded_by)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_payment_proof_document(
    pool: &PgPool,
    document_id: Uuid,
    patient_id: Uuid,
    order_id: Uuid,
    uploaded_by: Uuid,
    auto_name: &str,
    notes: Option<&str>,
) {
    sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, order_id, auto_name, original_filename, art, category,
                status, visibility, is_medical, version_root_document_id, version_number,
                uploaded_by, ursprung, notes
           ) VALUES (
                $1, $2, $3, $4, 'proof.pdf', 'payment_proof', 'finance',
                'active', 'patient_visible', false, $1, 1,
                $5, 'patient_portal', $6
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(order_id)
    .bind(auto_name)
    .bind(uploaded_by)
    .bind(notes)
    .execute(pool)
    .await
    .unwrap();
}

async fn create_quote(app: &axum::Router, bearer: &str, order_id: Uuid) -> Value {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        bearer,
        Some(json!({
            "notes": "Invoice-ready quote"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    body
}

/// Creates and releases an invoice, then gives it `due_date`. A release needs a
/// due date on or after the invoice date, so tests that need an overdue
/// invoice move the date afterwards, as time passing would.
async fn create_sent_invoice(
    app: &axum::Router,
    pool: &PgPool,
    bearer: &str,
    quote_id: &str,
    invoice_type: &str,
    due_date: &str,
) -> Value {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        bearer,
        Some(json!({ "invoice_type": invoice_type })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let invoice_id = body["id"].as_str().unwrap();
    identify_invoice_payer(pool, invoice_id).await;
    let mut released = release_invoice(app, bearer, invoice_id).await;
    sqlx::query("UPDATE invoices SET due_date = $2::date WHERE id = $1::uuid")
        .bind(invoice_id)
        .bind(due_date)
        .execute(pool)
        .await
        .unwrap();
    released["due_date"] = json!(due_date);
    released
}

/// The signed Kostenübernahmeerklärung of the invoice's order and the payer's
/// identity document, as staff file them for a third party named on the
/// patient's side (owner 2026-11-04: required before the release).
async fn identify_invoice_payer(pool: &PgPool, invoice_id: &str) {
    for (art, template, signed) in [
        (
            "cost_coverage_declaration",
            Some("cost_coverage_declaration"),
            true,
        ),
        ("payer_identity", None, false),
    ] {
        sqlx::query(
            r#"INSERT INTO documents (
                   id, patient_id, order_id, auto_name, original_filename, art, category,
                   status, visibility, is_medical, mime_type, generated_template_id,
                   signed_at, version_root_document_id, version_number, uploaded_by
               )
               SELECT doc_id, i.patient_id, i.order_id, $2, $2 || '.pdf', $2, 'finance',
                      'active', 'internal', false, 'application/pdf', $3,
                      CASE WHEN $4 THEN now() END, doc_id, 1,
                      (SELECT id FROM users ORDER BY created_at LIMIT 1)
               FROM invoices i, (SELECT gen_random_uuid() AS doc_id) fresh
               WHERE i.id = $1::uuid"#,
        )
        .bind(invoice_id)
        .bind(art)
        .bind(template)
        .bind(signed)
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn release_invoice(app: &axum::Router, bearer: &str, invoice_id: &str) -> Value {
    let (status, released) = json_request(
        app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        bearer,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "release invoice: {released:?}");
    released
}

async fn seed_sent_invoice_direct(
    pool: &PgPool,
    order_id: Uuid,
    patient_id: Uuid,
    created_by: Uuid,
    tag: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO invoices (
                order_id, patient_id, invoice_number, invoice_type, status,
                total_net, total_vat, total_gross, paid_amount, line_items, created_by
           ) VALUES (
                $1, $2, $3, 'final', 'sent',
                100, 19, 119, 0,
                '[{"description":"Consultation","quantity":"1","unit_price":"100","vat_rate":"19","line_net":"100","line_vat":"19","line_gross":"119"}]'::jsonb,
                $4
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-{tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn current_ledger_year() -> String {
    chrono::Utc::now().format("%Y").to_string()
}

fn accounting_entries_for_invoice_or_external<'a>(
    entries: &'a [Value],
    invoice_number: &str,
    external_invoice_number: &str,
) -> Vec<&'a Value> {
    entries
        .iter()
        .filter(|entry| {
            entry
                .get("invoice_number")
                .and_then(Value::as_str)
                .is_some_and(|value| value == invoice_number)
                || entry
                    .get("external_invoice_number")
                    .and_then(Value::as_str)
                    .is_some_and(|value| value == external_invoice_number)
        })
        .collect()
}

fn accounting_entries_for_invoice<'a>(
    entries: &'a [Value],
    invoice_number: &str,
) -> Vec<&'a Value> {
    entries
        .iter()
        .filter(|entry| {
            entry
                .get("invoice_number")
                .and_then(Value::as_str)
                .is_some_and(|value| value == invoice_number)
        })
        .collect()
}

fn accounting_amount_gross(entry: &Value) -> f64 {
    entry["amount_gross"].as_str().unwrap().parse().unwrap()
}

fn assert_money_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 0.01,
        "expected {expected}, got {actual}"
    );
}

#[tokio::test]
async fn invoice_creation_from_quote_marks_order_services_invoiced() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-final");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let leistung_id = seed_order_leistung(
        &pool,
        order_id,
        "Approved diagnostic package",
        220.0,
        "approved",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let invoiceable_quotes_path =
        format!("/api/v1/quotes?patient_id={patient_id}&invoiceable=true");

    let (status, body) =
        json_request(&app, "GET", &invoiceable_quotes_path, &billing_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["id"], quote_id);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({
            "invoice_type": "final",
            "due_date": "2026-05-15",
            "notes": "Final settlement"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["invoice_type"], "final");

    // A quote with an active final invoice leaves the invoiceable list but
    // stays in the plain one.
    let (status, invoiceable) =
        json_request(&app, "GET", &invoiceable_quotes_path, &billing_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(invoiceable.as_array().unwrap().is_empty());
    let (status, all_quotes) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes?patient_id={patient_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all_quotes.as_array().unwrap().len(), 1);
    assert_eq!(body["status"], "draft");
    // Drafts are numbered only when they are released.
    assert!(body["invoice_number"].is_null(), "{body}");
    assert!(body["released_at"].is_null(), "{body}");
    assert_eq!(body["order_id"], order_id.to_string());
    assert_eq!(body["quote_id"], quote_id);
    assert_eq!(body["line_items"].as_array().unwrap().len(), 1);

    // The draft only reserves the service; it is invoiced once released.
    let service_status = || async {
        sqlx::query_scalar::<_, String>("SELECT status FROM order_leistungen WHERE id = $1")
            .bind(leistung_id)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert_eq!(service_status().await, "approved");
    let draft_id = body["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices?patient_id={patient_id}&status=draft"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 1);

    let (status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{draft_id}/status"),
        &billing_bearer,
        Some(json!({
            "status": "sent",
            "due_date": (gmed_server::app_time::today() + chrono::Duration::days(14)).to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released}");
    assert_eq!(service_status().await, "invoiced");
}

#[tokio::test]
async fn invoice_inherits_head_order_payer_with_patient_scoped_relation() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("payer-inherit");
    let father = seed_patient(&pool, admin_id, &format!("{tag}-f")).await;
    let child = seed_patient(&pool, admin_id, &format!("{tag}-c")).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, father, pm_id, admin_id).await;
    seed_patient_assignment(&pool, child, pm_id, admin_id).await;

    let head = seed_order(&pool, father, admin_id, &format!("{tag}-head")).await;
    let sub = seed_order(&pool, child, admin_id, &format!("{tag}-sub")).await;
    seed_order_leistung(&pool, head, "Head service", 100.0, "approved").await;
    seed_order_leistung(&pool, sub, "Sub service", 80.0, "approved").await;

    // The father, as a relation of his own patient record, is the designated payer.
    let father_relation: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patient_relations (patient_id, related_name, relation_type)
           VALUES ($1, 'Familienoberhaupt', 'parent') RETURNING id"#,
    )
    .bind(father)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Group the child's order under the father's, and set the head's payer.
    sqlx::query("UPDATE orders SET order_role = 'sub', head_order_id = $2 WHERE id = $1")
        .bind(sub)
        .bind(head)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        r#"UPDATE orders SET order_role = 'main',
               payer_patient_relation_id = $2,
               payer_contact_name = 'Vater zahlt für die Familie',
               payer_contact_relationship = 'Vater',
               payer_contact_email = 'vater@example.com',
               payer_address_street = 'Familienweg 1',
               payer_address_zip = '80331',
               payer_address_city = 'München',
               payer_address_country = 'Deutschland',
               payer_role = 'cost_bearer'
           WHERE id = $1"#,
    )
    .bind(head)
    .bind(father_relation)
    .execute(&pool)
    .await
    .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    // Invoice off the SUB order: the free-text payer flows through, but the
    // head's relation belongs to the father, not the child, so it is not carried.
    let sub_quote = create_quote(&app, &pm_bearer, sub).await;
    let sub_invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        sub_quote["id"].as_str().unwrap(),
        "final",
        "2026-05-15",
    )
    .await;
    let sub_invoice_id = Uuid::parse_str(sub_invoice["id"].as_str().unwrap()).unwrap();
    let (name, relationship, rel): (Option<String>, Option<String>, Option<Uuid>) = sqlx::query_as(
        "SELECT payer_contact_name, payer_contact_relationship, payer_patient_relation_id
         FROM invoices WHERE id = $1",
    )
    .bind(sub_invoice_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name.as_deref(), Some("Vater zahlt für die Familie"));
    assert_eq!(relationship.as_deref(), Some("Vater"));
    assert_eq!(rel, None, "cross-patient relation must not be inherited");

    // Invoice off the HEAD order itself: now the relation belongs to the invoice
    // patient (the father), so it is carried through.
    let head_quote = create_quote(&app, &pm_bearer, head).await;
    let head_invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        head_quote["id"].as_str().unwrap(),
        "final",
        "2026-05-15",
    )
    .await;
    let head_invoice_id = Uuid::parse_str(head_invoice["id"].as_str().unwrap()).unwrap();
    let (name, rel): (Option<String>, Option<Uuid>) = sqlx::query_as(
        "SELECT payer_contact_name, payer_patient_relation_id FROM invoices WHERE id = $1",
    )
    .bind(head_invoice_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name.as_deref(), Some("Vater zahlt für die Familie"));
    assert_eq!(rel, Some(father_relation));
}

#[tokio::test]
async fn patient_invoice_amount_redaction_hides_api_amounts_and_blocks_pdf() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-redaction");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let invoice_id = seed_sent_invoice_direct(&pool, order_id, patient_id, billing_id, &tag).await;

    let billing_bearer = auth_header_for(billing_id, "billing");
    let patient_bearer = auth_header_for(patient_user_id, "patient");

    let (status, updated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/visibility"),
        &billing_bearer,
        Some(json!({
            "portal_visible": true,
            "hide_amounts_from_patient": true,
            "visibility_note": "paid by family"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["hide_amounts_from_patient"], true);
    assert_eq!(
        updated["portal_visibility"]["amounts_visible_to_patient"],
        false
    );
    assert_eq!(
        updated["portal_visibility"]["pdf_visible_to_patient"],
        false
    );

    let (status, invoices) =
        json_request(&app, "GET", "/api/v1/me/invoices", &patient_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let item = invoices
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_str() == Some(&invoice_id.to_string()))
        .expect("redacted invoice visible in portal list");
    assert!(item["total_gross"].is_null());
    assert!(item["balance_due"].is_null());
    assert_eq!(
        item["portal_visibility"]["redaction_reason"].as_str(),
        Some("amounts_hidden_from_patient")
    );

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/me/invoices/{invoice_id}"),
        &patient_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(detail["total_net"].is_null());
    assert_eq!(detail["line_items"].as_array().unwrap().len(), 0);
    // Staff working context stays in the staff workspace: the internal
    // visibility note ("paid by family"), advances available for crediting
    // and the supporting documents list.
    for key in [
        "visibility_note",
        "available_prepayments",
        "supporting_documents",
        "contract_id",
    ] {
        assert!(detail.get(key).is_none(), "{key} leaked: {detail}");
    }
    assert!(!detail.to_string().contains("paid by family"));
    assert_eq!(detail["prepayment_allocations"], json!([]));

    let (status, _, _) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/me/invoices/{invoice_id}/pdf"),
        &patient_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn patient_portal_payment_proofs_are_scoped_to_invoice_number() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-proof-scope");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let invoice_one_id = seed_sent_invoice_direct(
        &pool,
        order_id,
        patient_id,
        billing_id,
        &format!("{tag}-one"),
    )
    .await;
    let invoice_two_id = seed_sent_invoice_direct(
        &pool,
        order_id,
        patient_id,
        billing_id,
        &format!("{tag}-two"),
    )
    .await;
    let invoice_one_number: String =
        sqlx::query_scalar("SELECT invoice_number FROM invoices WHERE id = $1")
            .bind(invoice_one_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    let proof_name = format!("Payment proof {invoice_one_number}");
    let proof_notes = format!("invoice:{invoice_one_id}");
    seed_payment_proof_document(
        &pool,
        Uuid::new_v4(),
        patient_id,
        order_id,
        patient_user_id,
        &proof_name,
        Some(&proof_notes),
    )
    .await;

    let patient_bearer = auth_header_for(patient_user_id, "patient");
    let (status, invoices) =
        json_request(&app, "GET", "/api/v1/me/invoices", &patient_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let invoice_items = invoices.as_array().unwrap();
    let invoice_one = invoice_items
        .iter()
        .find(|item| item["id"].as_str() == Some(&invoice_one_id.to_string()))
        .expect("first invoice in portal list");
    let invoice_two = invoice_items
        .iter()
        .find(|item| item["id"].as_str() == Some(&invoice_two_id.to_string()))
        .expect("second invoice in portal list");
    assert_eq!(invoice_one["payment_proof_count"], 1);
    assert_eq!(invoice_two["payment_proof_count"], 0);

    let (status, detail_one) = json_request(
        &app,
        "GET",
        &format!("/api/v1/me/invoices/{invoice_one_id}"),
        &patient_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_one["payment_proof_count"], 1);

    let (status, detail_two) = json_request(
        &app,
        "GET",
        &format!("/api/v1/me/invoices/{invoice_two_id}"),
        &patient_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail_two["payment_proof_count"], 0);
}

#[tokio::test]
async fn package_consumption_tracks_overage_approval_and_invoice_linkage() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("package-consumption");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(
        &pool,
        order_id,
        "Package eligible service",
        100.0,
        "approved",
    )
    .await;

    let standard_profile_id: Uuid =
        sqlx::query_scalar("SELECT id FROM tax_profiles WHERE profile_key = 'standard_vat'")
            .fetch_one(&pool)
            .await
            .unwrap();

    let (status, package) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing_bearer,
        Some(json!({
            "package_key": format!("pkg_{tag}"),
            "name": "Package consumption test",
            "base_price_net": 100,
            "items": [{
                "description": "Included interpreter hour",
                "included_quantity": 1,
                "unit_label": "hour",
                "overage_unit_price_net": 50,
                "tax_profile_id": standard_profile_id,
                "requires_patient_approval": false
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let package_id = package["id"].as_str().unwrap();
    let package_item_id = package["items"][0]["id"].as_str().unwrap();

    let (status, assigned) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/service-packages"),
        &billing_bearer,
        Some(json!({
            "package_id": package_id,
            "order_id": order_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let patient_service_package_id = assigned["id"].as_str().unwrap();

    let (status, consumption) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/patients/{patient_id}/service-packages/{patient_service_package_id}/consume"
        ),
        &billing_bearer,
        Some(json!({
            "package_item_id": package_item_id,
            "order_id": order_id,
            "quantity": 2,
            "notes": "second hour is overage"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(consumption["overage_quantity"], "1");
    assert_eq!(consumption["approval_status"], "pending");

    let (status, packages) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/service-packages"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let package_line = packages
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["package_item_id"].as_str() == Some(package_item_id))
        .unwrap();
    assert_eq!(package_line["used_quantity"], "2");
    assert_eq!(package_line["pending_overage_quantity"], "1");

    let (status, decision) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/patients/{patient_id}/service-packages/{patient_service_package_id}/overage-approval"
        ),
        &billing_bearer,
        Some(json!({
            "package_item_id": package_item_id,
            "approval_status": "approved"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(decision["updated_count"], 1);

    let (status, pending_consumption) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/patients/{patient_id}/service-packages/{patient_service_package_id}/consume"
        ),
        &billing_bearer,
        Some(json!({
            "package_item_id": package_item_id,
            "order_id": order_id,
            "quantity": 1,
            "notes": "third hour still pending approval"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pending_consumption["overage_quantity"], "1");
    assert_eq!(pending_consumption["approval_status"], "pending");

    let quote = create_quote(&app, &billing_bearer, order_id).await;
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote["id"].as_str().unwrap(),
        "final",
        "2026-05-15",
    )
    .await;
    let invoice_id = Uuid::parse_str(invoice["id"].as_str().unwrap()).unwrap();
    assert_eq!(invoice["total_net"], "150");
    assert_eq!(invoice["total_vat"], "28.5");
    assert_eq!(invoice["total_gross"], "178.5");
    let lines = invoice["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    let overage_line = lines
        .iter()
        .find(|line| line["source"].as_str() == Some("service_package_overage"))
        .expect("approved overage invoice line");
    assert_eq!(overage_line["quantity"], "1");
    assert_eq!(overage_line["unit_price"], "50");
    assert_eq!(overage_line["vat_rate"], "19");
    assert_eq!(overage_line["line_net"], "50");
    assert_eq!(overage_line["line_vat"], "9.5");
    assert_eq!(overage_line["line_gross"], "59.5");

    let links = sqlx::query(
        "SELECT approval_status, invoice_id FROM service_package_consumptions WHERE patient_service_package_id = $1 ORDER BY created_at",
    )
    .bind(Uuid::parse_str(patient_service_package_id).unwrap())
    .fetch_all(&pool)
    .await
    .unwrap();
    let approved_link = links
        .iter()
        .find(|row| row.try_get::<String, _>("approval_status").unwrap() == "approved")
        .expect("approved consumption");
    assert_eq!(
        approved_link
            .try_get::<Option<Uuid>, _>("invoice_id")
            .unwrap(),
        Some(invoice_id)
    );
    let pending_link = links
        .iter()
        .find(|row| row.try_get::<String, _>("approval_status").unwrap() == "pending")
        .expect("pending consumption");
    assert_eq!(
        pending_link
            .try_get::<Option<Uuid>, _>("invoice_id")
            .unwrap(),
        None
    );
}

/// QA 2026-10-31: both billing dialogs always send their lines, so the
/// overage never reached an invoice from the UI, and a cancelled invoice kept
/// it linked, so it could not be billed again.
#[tokio::test]
async fn approved_overage_goes_on_the_closing_invoice_however_lines_were_picked() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("package-overage-lines");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(
        &pool,
        order_id,
        "Package eligible service",
        100.0,
        "approved",
    )
    .await;
    let standard_profile_id: Uuid =
        sqlx::query_scalar("SELECT id FROM tax_profiles WHERE profile_key = 'standard_vat'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (status, package) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing_bearer,
        Some(json!({
            "package_key": format!("pkg_{tag}"),
            "name": "Package overage lines",
            "base_price_net": 100,
            "items": [{
                "description": "Included interpreter hour",
                "included_quantity": 1,
                "unit_label": "hour",
                "overage_unit_price_net": 50,
                "tax_profile_id": standard_profile_id,
                "requires_patient_approval": false
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{package}");
    let package_item_id = package["items"][0]["id"].as_str().unwrap();
    let (status, assigned) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/service-packages"),
        &billing_bearer,
        Some(json!({ "package_id": package["id"], "order_id": order_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{assigned}");
    let assigned_id = assigned["id"].as_str().unwrap();
    let (status, consumption) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/service-packages/{assigned_id}/consume"),
        &billing_bearer,
        Some(json!({ "package_item_id": package_item_id, "order_id": order_id, "quantity": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{consumption}");
    let (status, decision) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/service-packages/{assigned_id}/overage-approval"),
        &billing_bearer,
        Some(json!({ "package_item_id": package_item_id, "approval_status": "approved" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{decision}");

    let quote = create_quote(&app, &billing_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let selected = json!([{ "line_index": 0, "quantity": "1", "comment": "2. Quartal" }]);
    let has_overage = |invoice: &Value| {
        invoice["line_items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|line| line["source"] == "service_package_overage")
    };
    let cancel = |invoice_id: String| {
        let app = app.clone();
        let bearer = billing_bearer.clone();
        async move {
            let (status, body) = json_request(
                &app,
                "POST",
                &format!("/api/v1/invoices/{invoice_id}/status"),
                &bearer,
                Some(json!({ "status": "cancelled" })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    let linked = || async {
        sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT invoice_id FROM service_package_consumptions WHERE patient_service_package_id = $1",
        )
        .bind(Uuid::parse_str(assigned_id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap()
    };

    // A final invoice from the quote dialog: the service with its comment,
    // and the overage on top.
    let (status, invoice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final", "line_items": selected })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice}");
    assert!(has_overage(&invoice), "{invoice}");
    assert_eq!(invoice["line_items"][0]["comment"], "2. Quartal");
    assert_eq!(invoice["total_gross"], "178.5");
    let first_id = invoice["id"].as_str().unwrap().to_string();
    assert_eq!(
        linked().await.map(|id| id.to_string()),
        Some(first_id.clone())
    );

    // Cancelled: the overage is open again.
    cancel(first_id).await;
    assert_eq!(linked().await, None);

    // The constructor's interim invoice that bills everything still open
    // closes the quote just the same.
    let (status, interim) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/billing-invoices"),
        &billing_bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "quote_id": quote_id,
            "invoice_type": "interim",
            "line_items": selected,
            "external_invoice_ids": [],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{interim}");
    assert!(has_overage(&interim), "{interim}");
    assert_eq!(interim["total_gross"], "178.5");
    assert_eq!(
        linked().await.map(|id| id.to_string()).as_deref(),
        interim["id"].as_str()
    );
}

#[tokio::test]
async fn partial_invoice_leaves_the_approved_overage_for_the_closing_one() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("package-overage-partial");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let first = seed_order_leistung(&pool, order_id, "First service", 100.0, "approved").await;
    seed_order_leistung(&pool, order_id, "Second service", 40.0, "approved").await;
    let package_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO service_packages (package_key, name, base_price_net)
           VALUES ($1, 'Overage on a partial invoice', 100)
           RETURNING id"#,
    )
    .bind(format!("pkg_{tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let assigned_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patient_service_packages (patient_id, package_id, order_id)
           VALUES ($1, $2, $3)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(package_id)
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO service_package_consumptions (
               patient_service_package_id, order_id, order_leistung_id, quantity, overage_quantity,
               requires_patient_approval, approval_status, unit_price_net_snapshot,
               currency_snapshot, vat_rate_snapshot
           ) VALUES ($1, $2, $3, 2, 1, true, 'approved', 50, 'EUR', 19)"#,
    )
    .bind(assigned_id)
    .bind(order_id)
    .bind(first)
    .execute(&pool)
    .await
    .unwrap();

    let quote = create_quote(&app, &billing_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let (status, partial) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": "1" }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{partial}");
    assert_eq!(
        partial["line_items"].as_array().unwrap().len(),
        1,
        "{partial}"
    );

    // The final invoice is no first settlement any more: it closes the quote
    // and takes the overage, also without a line selection.
    let (status, closing) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{closing}");
    let sources = closing["line_items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["source"].as_str().map(str::to_string))
        .collect::<Vec<_>>();
    assert_eq!(
        sources
            .iter()
            .flatten()
            .filter(|source| *source == "service_package_overage")
            .count(),
        1,
        "{closing}"
    );
}

/// QA 2026-11-01, X3 NEW-1: overage approved after the quote was billed in full
/// was on no invoice and the order closed over it.
#[tokio::test]
async fn overage_approved_after_the_final_invoice_holds_the_close_and_goes_on_an_interim_invoice() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("package-overage-late");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Only service", 100.0, "approved").await;
    let quote = create_quote(&app, &billing_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let (status, final_invoice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{final_invoice}");
    release_invoice(&app, &billing_bearer, final_invoice["id"].as_str().unwrap()).await;

    // Nothing open yet: the interim route stays refused.
    let invoices_path = format!("/api/v1/quotes/{quote_id}/invoices");
    let interim_request = || {
        json_request(
            &app,
            "POST",
            &invoices_path,
            &billing_bearer,
            Some(json!({ "invoice_type": "interim" })),
        )
    };
    let (status, body) = interim_request().await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    let package_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO service_packages (package_key, name, base_price_net)
           VALUES ($1, 'Late overage', 100)
           RETURNING id"#,
    )
    .bind(format!("pkg_{tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let assigned_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patient_service_packages (patient_id, package_id, order_id)
           VALUES ($1, $2, $3)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(package_id)
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let consumption_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO service_package_consumptions (
               patient_service_package_id, order_id, quantity, overage_quantity,
               requires_patient_approval, approval_status, unit_price_net_snapshot,
               currency_snapshot, vat_rate_snapshot
           ) VALUES ($1, $2, 1, 1, true, 'pending', 95, 'EUR', 19)
           RETURNING id"#,
    )
    .bind(assigned_id)
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query("UPDATE orders SET phase = 'closure' WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    // Operational follow-up readiness is decoupled from billing, while
    // `billing_closed` still reports open package overages.
    let (status, order_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order_detail}");
    assert_eq!(
        order_detail["followup_flow"]["billing_closed"], false,
        "{order_detail}"
    );

    sqlx::query(
        "UPDATE service_package_consumptions SET approval_status = 'approved' WHERE id = $1",
    )
    .bind(consumption_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, order_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order_detail}");
    assert_eq!(
        order_detail["followup_flow"]["billing_closed"], false,
        "{order_detail}"
    );

    // The quote stays open for this one bill; a final invoice beside the
    // active one does not.
    let (status, listed) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes?invoiceable=true&order_id={order_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let listed = &listed.as_array().unwrap()[0];
    assert_eq!(listed["open_package_overage_gross"], "113.05", "{listed}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    let (status, interim) = interim_request().await;
    assert_eq!(status, StatusCode::CREATED, "{interim}");
    let lines = interim["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{interim}");
    assert_eq!(lines[0]["source"], "service_package_overage", "{interim}");
    assert_eq!(interim["total_gross"], "113.05", "{interim}");
    let linked: Option<Uuid> =
        sqlx::query_scalar("SELECT invoice_id FROM service_package_consumptions WHERE id = $1")
            .bind(consumption_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        linked.map(|id| id.to_string()).as_deref(),
        interim["id"].as_str()
    );
    release_invoice(&app, &billing_bearer, interim["id"].as_str().unwrap()).await;
    let (status, order_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order_detail}");
    let readiness = &order_detail["followup_flow"];
    assert!(readiness["blocking_reasons"].is_array(), "{order_detail}");
    assert!(
        !readiness["blocking_reasons"]
            .to_string()
            .contains("overage"),
        "{readiness}"
    );
}

/// QA 2026-11-01, Z1 N1: the reverse of Y2 B1. An unpaid advance for the whole
/// quote and an interim invoice asked for 1.238 against a quote of 738. Paid
/// money asks for nothing: it is credited into the interim invoice by hand.
#[tokio::test]
async fn interim_invoice_leaves_what_an_unpaid_advance_asks_for() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("interim-open-advance");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    seed_agency_invoice_settings(&pool, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "First part", 500.0, "approved").await;
    seed_order_leistung(&pool, order_id, "Second part", 238.0, "approved").await;
    let quote = create_quote(&app, &billing_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let quote_lines: Value =
        sqlx::query_scalar("SELECT line_items FROM quotes WHERE id = $1::uuid")
            .bind(quote_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let first = line_index_by_description(&quote_lines, "First part");
    let second = line_index_by_description(&quote_lines, "Second part");
    let invoices_path = format!("/api/v1/quotes/{quote_id}/invoices");
    let request =
        |body: Value| json_request(&app, "POST", &invoices_path, &billing_bearer, Some(body));
    let interim_of = |line_index: usize| {
        json!({
            "invoice_type": "interim",
            "line_items": [{ "line_index": line_index, "quantity": "1" }],
        })
    };

    // An advance for the second part, released and unpaid.
    let (status, advance) = request(json!({
        "invoice_type": "advance",
        "advance_basis": "positions",
        "line_items": [{ "line_index": second, "quantity": "1" }],
    }))
    .await;
    assert_eq!(status, StatusCode::CREATED, "{advance}");
    let advance_id = advance["id"].as_str().unwrap();
    release_invoice(&app, &billing_bearer, advance_id).await;

    // The whole quote does not fit beside it; the rest of the quote does, and
    // nothing is left of the refused draft.
    let (status, body) = request(json!({ "invoice_type": "interim" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "interim_over_open_advance", "{body}");
    let (status, interim) = request(interim_of(first)).await;
    assert_eq!(status, StatusCode::CREATED, "{interim}");
    let (status, body) = request(interim_of(second)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "interim_over_open_advance", "{body}");

    // Paid, the advance no longer asks for anything: billing credits it.
    pay_invoice_in_full(&app, &billing_bearer, advance_id, "ADVANCE").await;
    let (status, interim) = request(interim_of(second)).await;
    assert_eq!(status, StatusCode::CREATED, "{interim}");
}

/// QA 2026-11-01, Y2 B1: an advance for the whole quote beside an interim
/// invoice billed 1.238 against a quote of 738.
#[tokio::test]
async fn advance_invoice_takes_only_what_interim_invoices_leave_of_the_quote() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("advance-part-billed");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "First part", 500.0, "approved").await;
    seed_order_leistung(&pool, order_id, "Second part", 238.0, "approved").await;
    let quote = create_quote(&app, &billing_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let invoices_path = format!("/api/v1/quotes/{quote_id}/invoices");
    let request =
        |body: Value| json_request(&app, "POST", &invoices_path, &billing_bearer, Some(body));

    // A draft advance of the whole quote, made while nothing was billed.
    let (status, draft_advance) = request(json!({ "invoice_type": "advance" })).await;
    assert_eq!(status, StatusCode::CREATED, "{draft_advance}");
    let draft_advance_id = draft_advance["id"].as_str().unwrap();

    let (status, interim) = request(json!({
        "invoice_type": "interim",
        "line_items": [{ "line_index": 0, "quantity": "1" }],
    }))
    .await;
    assert_eq!(status, StatusCode::CREATED, "{interim}");
    release_invoice(&app, &billing_bearer, interim["id"].as_str().unwrap()).await;

    // The draft from before the interim invoice is not released over it.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{draft_advance_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "advance_over_billed_quote", "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{draft_advance_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "cancelled", "reason": "Teilrechnung erstellt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The billed line is not offered, in any form of the request.
    let (status, body) = request(json!({
        "invoice_type": "advance",
        "advance_basis": "positions",
        "line_items": [{ "line_index": 0, "quantity": "1" }],
    }))
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // A prepayment above what is left is refused with its reason.
    sqlx::query("UPDATE orders SET prepayment_amount = 500 WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) =
        request(json!({ "invoice_type": "advance", "advance_basis": "prepayment" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "advance_over_billed_quote", "{body}");

    // Inside what is left it goes through.
    sqlx::query("UPDATE orders SET prepayment_amount = 100 WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, prepayment) =
        request(json!({ "invoice_type": "advance", "advance_basis": "prepayment" })).await;
    assert_eq!(status, StatusCode::CREATED, "{prepayment}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/invoices/{}/status",
            prepayment["id"].as_str().unwrap()
        ),
        &billing_bearer,
        Some(json!({ "status": "cancelled", "reason": "Test" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Without a prepayment the advance takes the open line alone.
    sqlx::query("UPDATE orders SET prepayment_amount = NULL WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, advance) = request(json!({ "invoice_type": "advance" })).await;
    assert_eq!(status, StatusCode::CREATED, "{advance}");
    assert_eq!(
        advance["line_items"].as_array().unwrap().len(),
        1,
        "{advance}"
    );
    assert_eq!(
        advance["line_items"][0]["description"], "Second part",
        "{advance}"
    );
    release_invoice(&app, &billing_bearer, advance["id"].as_str().unwrap()).await;
}

/// QA 2026-12-08, T1-01: the advance of a replaced estimate version still
/// asks for its money, so the new version takes only what is left beside it
/// (advances of 5.339,82 were released on an order of 3.634,11).
#[tokio::test]
async fn advance_of_a_new_estimate_version_counts_the_advances_of_the_replaced_one() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("advance-new-version");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "First part", 500.0, "approved").await;
    seed_order_leistung(&pool, order_id, "Second part", 238.0, "approved").await;
    let first_quote = create_quote(&app, &billing_bearer, order_id).await;
    let line_of = |quote: &Value, description: &str| {
        quote["line_items"]
            .as_array()
            .unwrap()
            .iter()
            .position(|line| line["description"] == description)
            .unwrap()
    };

    // The first part as an advance of the first version, released.
    let (status, advance) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/quotes/{}/invoices",
            first_quote["id"].as_str().unwrap()
        ),
        &billing_bearer,
        Some(json!({
            "invoice_type": "advance",
            "advance_basis": "positions",
            "line_items": [{ "line_index": line_of(&first_quote, "First part"), "quantity": "1" }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{advance}");
    release_invoice(&app, &billing_bearer, advance["id"].as_str().unwrap()).await;

    // A third service makes a new version that replaces the first.
    seed_order_leistung(&pool, order_id, "Third part", 100.0, "approved").await;
    let second_quote = create_quote(&app, &billing_bearer, order_id).await;
    assert_eq!(
        second_quote["superseded_quotes"][0]["id"], first_quote["id"],
        "{second_quote}"
    );
    let invoices_path = format!(
        "/api/v1/quotes/{}/invoices",
        second_quote["id"].as_str().unwrap()
    );
    let advance_of = |parts: &[&str]| {
        json!({
            "invoice_type": "advance",
            "advance_basis": "positions",
            "line_items": parts
                .iter()
                .map(|part| json!({ "line_index": line_of(&second_quote, part), "quantity": "1" }))
                .collect::<Vec<_>>(),
        })
    };

    // Every line of the new version beside the first advance is more than the
    // order holds: the release is refused and nothing is released.
    let (status, whole) = json_request(
        &app,
        "POST",
        &invoices_path,
        &billing_bearer,
        Some(advance_of(&["First part", "Second part", "Third part"])),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{whole}");
    let whole_path = format!("/api/v1/invoices/{}/status", whole["id"].as_str().unwrap());
    let (status, body) = json_request(
        &app,
        "POST",
        &whole_path,
        &billing_bearer,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "advance_over_billed_quote", "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &whole_path,
        &billing_bearer,
        Some(json!({ "status": "cancelled", "reason": "Neue Version" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // What the first advance does not ask for goes through.
    let (status, rest) = json_request(
        &app,
        "POST",
        &invoices_path,
        &billing_bearer,
        Some(advance_of(&["Second part", "Third part"])),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{rest}");
    release_invoice(&app, &billing_bearer, rest["id"].as_str().unwrap()).await;
}

/// QA 2026-11-01, Y2 B2, B3, B4, B5: an approved overage that nothing can bill
/// held the order for good; a decline changed nothing and said 200; a closed
/// order took new consumption.
#[tokio::test]
async fn overage_without_a_price_or_a_quote_has_a_way_out() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("overage-way-out");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let package_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO service_packages (package_key, name, base_price_net)
           VALUES ($1, 'No overage price', 100)
           RETURNING id"#,
    )
    .bind(format!("pkg_{tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let item_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO service_package_items (package_id, description, included_quantity)
           VALUES ($1, 'Hours', 1)
           RETURNING id"#,
    )
    .bind(package_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let assigned_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patient_service_packages (patient_id, package_id, order_id)
           VALUES ($1, $2, $3)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(package_id)
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let consume_path =
        format!("/api/v1/patients/{patient_id}/service-packages/{assigned_id}/consume");
    let approval_path =
        format!("/api/v1/patients/{patient_id}/service-packages/{assigned_id}/overage-approval");

    // Inside the tariff no price is needed; beyond it the price is asked for up front.
    let (status, body) = json_request(
        &app,
        "POST",
        &consume_path,
        &billing_bearer,
        Some(json!({ "package_item_id": item_id, "order_id": order_id, "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &consume_path,
        &billing_bearer,
        Some(json!({ "package_item_id": item_id, "order_id": order_id, "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["message"], "Overage needs a price on the package item");

    // Such a row of before this rule: approved, without a price.
    let consumption_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO service_package_consumptions (
               patient_service_package_id, package_item_id, order_id, quantity, overage_quantity,
               requires_patient_approval, approval_status, unit_price_net_snapshot,
               currency_snapshot, vat_rate_snapshot
           ) VALUES ($1, $2, $3, 1, 1, true, 'approved', 0, 'EUR', 19)
           RETURNING id"#,
    )
    .bind(assigned_id)
    .bind(item_id)
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query("UPDATE orders SET phase = 'closure' WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, order_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order_detail}");
    assert_eq!(
        order_detail["followup_flow"]["billing_closed"], false,
        "{order_detail}"
    );

    // A plain decline finds nothing pending and says so.
    let (status, body) = json_request(
        &app,
        "POST",
        &approval_path,
        &billing_bearer,
        Some(json!({ "package_item_id": item_id, "approval_status": "declined" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // Taking an approval back needs a reason, and the reason is audited.
    let withdraw = |notes: Value| {
        json_request(
            &app,
            "POST",
            &approval_path,
            &billing_bearer,
            Some(json!({
                "package_item_id": item_id,
                "approval_status": "declined",
                "withdraw_approved": true,
                "notes": notes,
            })),
        )
    };
    let (status, body) = withdraw(json!("  ")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    sqlx::query("UPDATE service_package_consumptions SET notes = 'Termin 12.11.' WHERE id = $1")
        .bind(consumption_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = withdraw(json!("Kein Preis vereinbart")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["updated_count"], 1, "{body}");
    let (stored, note): (String, Option<String>) = sqlx::query_as(
        "SELECT approval_status, notes FROM service_package_consumptions WHERE id = $1",
    )
    .bind(consumption_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored, "declined");
    // QA 2026-11-01, Z1 N4: the row's own note stays, the audit names the row.
    assert_eq!(
        note.as_deref(),
        Some("Termin 12.11.\nKein Preis vereinbart")
    );
    let context: Value = sqlx::query_scalar(
        r#"SELECT context FROM audit_log
           WHERE action = 'update_package_overage_approval' AND entity_id = $1
           ORDER BY id DESC LIMIT 1"#,
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(context["reason"], "Kein Preis vereinbart");
    assert_eq!(context["consumptions"][0]["id"], json!(consumption_id));
    assert!(
        context["consumptions"][0]["overage_quantity"].is_string(),
        "{context}"
    );
    assert!(
        context["consumptions"][0]["amount_net"].is_string(),
        "{context}"
    );
    let (status, body) = withdraw(json!("Noch einmal")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // A priced overage without a quote still marks billing as not closed.
    sqlx::query(
        r#"INSERT INTO service_package_consumptions (
               patient_service_package_id, package_item_id, order_id, quantity, overage_quantity,
               requires_patient_approval, approval_status, unit_price_net_snapshot,
               currency_snapshot, vat_rate_snapshot
           ) VALUES ($1, $2, $3, 1, 1, true, 'approved', 95, 'EUR', 19)"#,
    )
    .bind(assigned_id)
    .bind(item_id)
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, order_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/orders/{order_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order_detail}");
    assert_eq!(
        order_detail["followup_flow"]["billing_closed"], false,
        "{order_detail}"
    );

    // A completed order takes no consumption.
    sqlx::query("UPDATE orders SET status = 'completed' WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &consume_path,
        &billing_bearer,
        Some(json!({ "package_item_id": item_id, "order_id": order_id, "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "order_closed_for_new_services", "{body}");
}

/// QA 2026-11-01, X1 N1: an advance beside a final invoice billed the quote a
/// second time, also through a draft left over from before the final invoice.
#[tokio::test]
async fn advance_invoice_is_refused_beside_a_final_invoice() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("advance-beside-final");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Billed once", 200.0, "approved").await;
    let quote = create_quote(&app, &billing_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let invoices_path = format!("/api/v1/quotes/{quote_id}/invoices");

    let (status, draft_advance) = json_request(
        &app,
        "POST",
        &invoices_path,
        &billing_bearer,
        Some(json!({ "invoice_type": "advance" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft_advance}");
    let draft_advance_id = draft_advance["id"].as_str().unwrap();
    let (status, final_invoice) = json_request(
        &app,
        "POST",
        &invoices_path,
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{final_invoice}");
    let final_id = final_invoice["id"].as_str().unwrap();
    release_invoice(&app, &billing_bearer, final_id).await;

    // The final invoice is the bill: the old draft is not released beside it.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{draft_advance_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "advance_beside_final_invoice", "{body}");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{draft_advance_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "cancelled", "reason": "Schlussrechnung erstellt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for basis in ["positions", "prepayment"] {
        let (status, body) = json_request(
            &app,
            "POST",
            &invoices_path,
            &billing_bearer,
            Some(json!({ "invoice_type": "advance", "advance_basis": basis })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
    }
}

/// QA 2026-11-01, X3 NEW-4: a final invoice without a line selection kept the
/// stored quote lines with no quote index, so a credit note on a whole line
/// gave nothing back to the quote.
#[tokio::test]
async fn final_invoice_without_a_selection_gives_a_fully_credited_line_back() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("final-no-selection-credit");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Stays billed", 100.0, "approved").await;
    seed_order_leistung(&pool, order_id, "Credited line", 40.0, "approved").await;
    let quote = create_quote(&app, &billing_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let (status, final_invoice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{final_invoice}");
    let final_id = final_invoice["id"].as_str().unwrap();
    release_invoice(&app, &billing_bearer, final_id).await;

    let lines = final_invoice["line_items"].as_array().unwrap();
    let credited_index = lines
        .iter()
        .position(|line| line["description"] == "Credited line")
        .unwrap();
    assert_eq!(lines[credited_index]["quote_line_index"], credited_index);
    let (status, credit) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{final_id}/credit-notes"),
        &billing_bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{
                "line_index": credited_index,
                "amount_gross": lines[credited_index]["line_gross"],
            }],
            "reason": "Leistung entfällt",
            "issued_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{credit}");

    let (status, again) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "interim" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{again}");
    let lines = again["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{again}");
    assert_eq!(lines[0]["description"], "Credited line", "{again}");
}

#[tokio::test]
async fn service_package_update_preserves_consumed_item_references() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("package-item-history");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let (status, package) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing_bearer,
        Some(json!({
            "package_key": format!("pkg_history_{tag}"),
            "name": "Package item history",
            "base_price_net": 100,
            "items": [{
                "description": "Historical interpreter hour",
                "included_quantity": 2,
                "unit_label": "hour",
                "requires_patient_approval": false
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let package_id = package["id"].as_str().unwrap();
    let package_item_id = package["items"][0]["id"].as_str().unwrap();

    let (status, assigned) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/service-packages"),
        &billing_bearer,
        Some(json!({
            "package_id": package_id,
            "order_id": order_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let patient_service_package_id = assigned["id"].as_str().unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/patients/{patient_id}/service-packages/{patient_service_package_id}/consume"
        ),
        &billing_bearer,
        Some(json!({
            "package_item_id": package_item_id,
            "order_id": order_id,
            "quantity": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, updated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/service-packages/{package_id}"),
        &billing_bearer,
        Some(json!({
            "package_key": format!("pkg_history_{tag}"),
            "name": "Package item history updated",
            "base_price_net": 120,
            "items": [{
                "id": package_item_id,
                "description": "Historical interpreter hour edited",
                "included_quantity": 3,
                "unit_label": "hour",
                "requires_patient_approval": false
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["items"][0]["id"], package_item_id);
    assert_eq!(
        updated["items"][0]["description"],
        "Historical interpreter hour edited"
    );

    let linked_item_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT package_item_id FROM service_package_consumptions WHERE patient_service_package_id = $1",
    )
    .bind(Uuid::parse_str(patient_service_package_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        linked_item_id,
        Some(Uuid::parse_str(package_item_id).unwrap())
    );

    let (status, packages) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/service-packages"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let package_line = packages
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["package_item_id"].as_str() == Some(package_item_id))
        .expect("consumed package item remains visible");
    assert_eq!(package_line["used_quantity"], "1");
}

#[tokio::test]
async fn service_package_rejects_unknown_item_references() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("package-item-references");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing_bearer,
        Some(json!({
            "package_key": format!("pkg_tax_{tag}"),
            "name": "Package with missing item tax profile",
            "items": [{
                "description": "Custom item",
                "included_quantity": 1,
                "tax_profile_id": Uuid::new_v4()
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "Package item tax profile not found");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing_bearer,
        Some(json!({
            "package_key": format!("pkg_service_{tag}"),
            "name": "Package with missing agency service",
            "items": [{
                "description": "Catalog-backed item",
                "included_quantity": 1,
                "agency_service_id": Uuid::new_v4()
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "Package item agency service not found");
}

#[tokio::test]
async fn service_package_pinned_catalog_price_is_validated_persisted_and_snapshotted() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("package-pinned-price");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;

    let (status, first_service) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &billing_bearer,
        Some(json!({
            "service_key": format!("package_pinned_{tag}"),
            "service_name": "Pinned package service",
            "unit_label": "hour",
            "unit_price": 90,
            "currency": "EUR",
            "vat_rate": 19,
            "is_active": true,
            "valid_from": "2026-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {first_service}");
    let first_service_id = first_service["id"].as_str().expect("first service id");

    // This version is deliberately outside the current period. Selecting it
    // explicitly must still freeze its own amount and VAT at consumption time.
    let (status, pinned_price) = json_request(
        &app,
        "POST",
        &format!("/api/v1/agency-services/{first_service_id}/price-versions"),
        &billing_bearer,
        Some(json!({
            "name": "Contracted future package price",
            "unit_price": 150,
            "currency": "EUR",
            "vat_rate": 7,
            "valid_from": "2027-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {pinned_price}");
    let pinned_price_id = pinned_price["id"].as_str().expect("pinned price id");

    let (status, second_service) = json_request(
        &app,
        "POST",
        "/api/v1/agency-services",
        &billing_bearer,
        Some(json!({
            "service_key": format!("package_wrong_owner_{tag}"),
            "service_name": "Other package service",
            "unit_label": "hour",
            "unit_price": 70,
            "currency": "EUR",
            "vat_rate": 19,
            "is_active": true,
            "valid_from": "2026-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {second_service}");
    let second_service_id = second_service["id"].as_str().expect("second service id");

    let (status, wrong_owner) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing_bearer,
        Some(json!({
            "package_key": format!("pkg_wrong_price_{tag}"),
            "name": "Wrong pinned price owner",
            "currency": "EUR",
            "base_price_net": 100,
            "items": [{
                "agency_service_id": second_service_id,
                "agency_service_price_version_id": pinned_price_id,
                "description": "Wrong service version",
                "included_quantity": 0,
                "unit_label": "hour"
            }]
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {wrong_owner}"
    );

    let (status, conflicting_mode) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing_bearer,
        Some(json!({
            "package_key": format!("pkg_conflicting_price_{tag}"),
            "name": "Conflicting package price mode",
            "currency": "EUR",
            "base_price_net": 100,
            "items": [{
                "agency_service_id": first_service_id,
                "agency_service_price_version_id": pinned_price_id,
                "description": "Two price modes",
                "included_quantity": 0,
                "unit_label": "hour",
                "overage_unit_price_net": 20
            }]
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "response: {conflicting_mode}"
    );

    let (status, package) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing_bearer,
        Some(json!({
            "package_key": format!("pkg_pinned_price_{tag}"),
            "name": "Pinned price package",
            "currency": "EUR",
            "base_price_net": 100,
            "items": [{
                "agency_service_id": first_service_id,
                "agency_service_price_version_id": pinned_price_id,
                "description": "Pinned future-priced hour",
                "included_quantity": 0,
                "unit_label": "hour"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "response: {package}");
    assert_eq!(
        package["items"][0]["agency_service_price_version_id"],
        pinned_price_id
    );
    let package_id = package["id"].as_str().expect("package id");
    let package_item_id = package["items"][0]["id"].as_str().expect("package item id");
    let persisted_price_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT agency_service_price_version_id FROM service_package_items WHERE id = $1",
    )
    .bind(Uuid::parse_str(package_item_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        persisted_price_id,
        Some(Uuid::parse_str(pinned_price_id).unwrap())
    );

    let (status, assigned) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/service-packages"),
        &billing_bearer,
        Some(json!({
            "package_id": package_id,
            "order_id": order_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {assigned}");
    let patient_package_id = assigned["id"].as_str().expect("patient package id");

    let (status, consumption) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/service-packages/{patient_package_id}/consume"),
        &billing_bearer,
        Some(json!({
            "package_item_id": package_item_id,
            "order_id": order_id,
            "quantity": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "response: {consumption}");

    let snapshot = sqlx::query(
        r#"SELECT agency_service_price_version_id, unit_price_net_snapshot,
                  vat_rate_snapshot, currency_snapshot
           FROM service_package_consumptions
           WHERE patient_service_package_id = $1 AND package_item_id = $2
           ORDER BY created_at DESC
           LIMIT 1"#,
    )
    .bind(Uuid::parse_str(patient_package_id).unwrap())
    .bind(Uuid::parse_str(package_item_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        snapshot
            .try_get::<Option<Uuid>, _>("agency_service_price_version_id")
            .unwrap(),
        Some(Uuid::parse_str(pinned_price_id).unwrap())
    );
    assert_eq!(
        snapshot
            .try_get::<rust_decimal::Decimal, _>("unit_price_net_snapshot")
            .unwrap()
            .normalize()
            .to_string(),
        "150"
    );
    assert_eq!(
        snapshot
            .try_get::<rust_decimal::Decimal, _>("vat_rate_snapshot")
            .unwrap()
            .normalize()
            .to_string(),
        "7"
    );
    assert_eq!(
        snapshot.try_get::<String, _>("currency_snapshot").unwrap(),
        "EUR"
    );
}

#[tokio::test]
async fn invoice_detail_explains_mixed_vat_sources() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("vat-mixed");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;

    let termin_profile_id: Uuid =
        sqlx::query_scalar("SELECT id FROM tax_profiles WHERE profile_key = 'termin_fee_0'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let standard_profile_id: Uuid =
        sqlx::query_scalar("SELECT id FROM tax_profiles WHERE profile_key = 'standard_vat'")
            .fetch_one(&pool)
            .await
            .unwrap();

    sqlx::query(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, vat_rate, status,
                tax_profile_id, vat_source
           ) VALUES
                ($1, 'Termin organization', 1, 100, 0, 'approved', $2, 'tax_profile'),
                ($1, 'Interpreter support', 1, 100, 19, 'approved', $3, 'tax_profile')"#,
    )
    .bind(order_id)
    .bind(termin_profile_id)
    .bind(standard_profile_id)
    .execute(&pool)
    .await
    .unwrap();

    let quote = create_quote(&app, &billing_bearer, order_id).await;
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote["id"].as_str().unwrap(),
        "final",
        "2026-05-15",
    )
    .await;
    assert_eq!(invoice["total_vat"], "19");

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{}", invoice["id"].as_str().unwrap()),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let lines = detail["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().any(|line| {
        line["vat_rate"] == "0"
            && line["vat_source"] == "tax_profile"
            && line["vat_source_explanation"]
                .as_str()
                .unwrap()
                .contains("Termin fee 0% VAT")
    }));
    assert!(lines.iter().any(|line| {
        line["vat_rate"] == "19"
            && line["vat_source"] == "tax_profile"
            && line["vat_source_explanation"]
                .as_str()
                .unwrap()
                .contains("Standard VAT")
    }));
}

#[tokio::test]
async fn patient_financial_summary_hides_margin_from_patient_manager() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("margin-hidden");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let invoice_id = seed_sent_invoice_direct(&pool, order_id, patient_id, billing_id, &tag).await;

    sqlx::query(
        r#"INSERT INTO accounting_entries (
                entry_kind, direction, category, source_invoice_id, order_id, patient_id,
                entry_date, description, amount_net, amount_vat, amount_gross, currency,
                metadata, created_by
           ) VALUES (
                'external_invoice_payment', 'expense', 'provider_expense', $1, $2, $3,
                CURRENT_DATE, 'Provider expense', 40, 7.6, 47.6, 'EUR',
                '{}'::jsonb, $4
           )"#,
    )
    .bind(invoice_id)
    .bind(order_id)
    .bind(patient_id)
    .bind(billing_id)
    .execute(&pool)
    .await
    .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let (status, summary) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/financial-summary"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(summary["margin_visible"], false);
    assert!(summary["expenses_gross"].is_null());
    assert!(summary["margin_net"].is_null());
}

#[tokio::test]
async fn invoice_list_returns_page_metadata_and_slices_results() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-pagination");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let billing_bearer = auth_header_for(billing_id, "billing");

    for index in 0..3 {
        let order_id = seed_order(&pool, patient_id, admin_id, &format!("{tag}-{index}")).await;
        seed_order_leistung(
            &pool,
            order_id,
            &format!("Paged line {index}"),
            100.0 + f64::from(index),
            "approved",
        )
        .await;
        let quote = create_quote(&app, &billing_bearer, order_id).await;
        let quote_id = quote["id"].as_str().unwrap();
        let _invoice = create_sent_invoice(
            &app,
            &pool,
            &billing_bearer,
            quote_id,
            "final",
            &format!("2026-05-{}", 10 + index),
        )
        .await;
    }

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices?patient_id={patient_id}&page=2&per_page=2"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["page"], 2);
    assert_eq!(body["per_page"], 2);
    assert_eq!(body["total"], 3);
    assert_eq!(body["total_pages"], 2);
    assert_eq!(body["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn second_active_non_advance_invoice_for_same_quote_is_rejected() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-duplicate");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Approved cost block", 180.0, "approved").await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "interim" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    // The final is still a draft: the refusal says the draft holds the
    // quantities (QA3 D S3-9).
    assert_eq!(body["error"], "quote_quantities_held_by_draft", "{body}");
    assert!(body["draft_invoice_id"].is_string(), "{body}");
}

/// An unreleased interim draft reserves the quote lines. The quote names the
/// draft (id, type, the lines it bills) so the billing dialogs can say why
/// nothing is left to bill and lead to it; after the release the quote names
/// no draft (owner 2026-11-28: the order vanished from «Промежуточный»).
#[tokio::test]
async fn quote_names_the_unreleased_draft_that_reserves_its_lines() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-draft-hold");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Planned service", 800.0, "planned").await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let listed_quote = || async {
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/quotes?invoiceable=true&order_id={order_id}"),
            &billing_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body.as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == quote_id)
            .cloned()
            .unwrap_or_else(|| panic!("quote missing from the invoiceable list: {body}"))
    };

    assert_eq!(listed_quote().await["draft_invoices"], json!([]));

    let (status, draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "interim" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_id = draft["id"].as_str().unwrap();

    let held = listed_quote().await;
    assert_eq!(
        held["draft_invoices"],
        json!([{ "id": draft_id, "invoice_type": "interim", "line_indexes": [0] }]),
        "{held}"
    );
    assert_eq!(held["line_items"][0]["remaining_quantity"], "0", "{held}");

    let (status, single) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{single}");
    assert_eq!(single["draft_invoices"][0]["id"], draft_id, "{single}");

    identify_invoice_payer(&pool, draft_id).await;
    let released = release_invoice(&app, &billing_bearer, draft_id).await;
    assert_ne!(released["status"], "draft", "{released}");

    let issued = listed_quote().await;
    assert_eq!(issued["draft_invoices"], json!([]), "{issued}");
    assert_eq!(
        issued["active_invoice_types"],
        json!(["interim"]),
        "{issued}"
    );
}

/// Cancelling an invoice returns each billed service to the stage it had
/// really reached: a service billed ahead of delivery is planned again and is
/// not counted as owed work.
#[tokio::test]
async fn cancelled_invoice_returns_services_to_their_real_stage() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-cancel-lines");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let planned = seed_order_leistung(&pool, order_id, "Billed ahead", 100.0, "planned").await;
    let approved = seed_order_leistung(&pool, order_id, "Approved work", 80.0, "approved").await;
    sqlx::query(
        "UPDATE order_leistungen SET delivered_at = now(), approved_at = now(), approved_by = $2 WHERE id = $1",
    )
    .bind(approved)
    .bind(pm_id)
    .execute(&pool)
    .await
    .unwrap();

    let dropped = seed_order_leistung(&pool, order_id, "Dropped transfer", 50.0, "planned").await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    // A service cancelled after the quote was made is not billed from it.
    sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2,
               cancellation_reason = 'No longer needed'
           WHERE id = $1"#,
    )
    .bind(dropped)
    .bind(pm_id)
    .execute(&pool)
    .await
    .unwrap();
    // The planned service is billed ahead by the quantity staff typed: a
    // final proposes nothing for it (QA 2026-11-19, S1-2).
    let (status, invoice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({
            "invoice_type": "final",
            "line_items": [
                { "line_index": 0, "quantity": 1 },
                { "line_index": 1, "quantity": 1 },
            ],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice}");
    assert_eq!(
        invoice["line_items"].as_array().unwrap().len(),
        2,
        "{invoice}"
    );
    assert_eq!(invoice["total_gross"], "214.2", "{invoice}");
    let line_status = |id: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, String>("SELECT status FROM order_leistungen WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    // The draft reserves the services; releasing it invoices them.
    assert_eq!(line_status(planned).await, "planned");
    assert_eq!(line_status(approved).await, "approved");
    let invoice_id = invoice["id"].as_str().unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(line_status(planned).await, "invoiced");
    assert_eq!(line_status(approved).await, "invoiced");
    assert_eq!(line_status(dropped).await, "cancelled");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "cancelled", "reason": "Falsch ausgestellt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(line_status(planned).await, "planned");
    assert_eq!(line_status(approved).await, "approved");
}

#[tokio::test]
async fn advance_invoice_does_not_consume_order_services() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-advance");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let leistung_id =
        seed_order_leistung(&pool, order_id, "Advance-billed program", 500.0, "approved").await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "advance" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["invoice_type"], "advance");

    let current_status: String =
        sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = $1")
            .bind(leistung_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(current_status, "approved");
}

/// The advance bills the required amount to the cent, also where no cent net
/// reaches a share's gross: 300 was billed as 300.01 and 87.40 as 87.41, which
/// left the advance part paid by 0.01 (QA 2026-11-01, W1 B1).
#[tokio::test]
async fn advance_invoice_gross_is_the_required_prepayment_to_the_cent() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-prepayment-cent");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    // Mixed rates: 300 of 776.10 is 212.60 at 0 % and 87.40 at 19 %.
    let mixed = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung_finance(&pool, mixed, "Organisation", 550.0, 0.0, false, "planned").await;
    seed_order_leistung_finance(&pool, mixed, "Dolmetscher", 190.0, 19.0, false, "planned").await;
    // One rate: 87.40 alone.
    let single = seed_order(&pool, patient_id, admin_id, &format!("{tag}-2")).await;
    seed_order_leistung_finance(&pool, single, "Dolmetscher", 190.0, 19.0, false, "planned").await;

    for (order_id, required, lines, net, vat) in [
        (mixed, "300", 2, "286.05", "13.95"),
        (single, "87.40", 1, "73.45", "13.95"),
    ] {
        let quote = create_quote(&app, &pm_bearer, order_id).await;
        let quote_id = quote["id"].as_str().unwrap().to_string();
        sqlx::query(
            "UPDATE orders SET prepayment_required = true, prepayment_amount = $2::numeric WHERE id = $1",
        )
        .bind(order_id)
        .bind(required)
        .execute(&pool)
        .await
        .unwrap();
        let (status, invoice) = json_request(
            &app,
            "POST",
            &format!("/api/v1/quotes/{quote_id}/invoices"),
            &billing_bearer,
            Some(json!({ "invoice_type": "advance", "advance_basis": "prepayment" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{invoice}");
        let invoice_id = Uuid::parse_str(invoice["id"].as_str().unwrap()).unwrap();
        let (total_net, total_vat, total_gross, line_items): (
            rust_decimal::Decimal,
            rust_decimal::Decimal,
            rust_decimal::Decimal,
            Value,
        ) = sqlx::query_as(
            "SELECT total_net, total_vat, total_gross, line_items FROM invoices WHERE id = $1",
        )
        .bind(invoice_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let dec = |value: &str| value.parse::<rust_decimal::Decimal>().unwrap();
        assert_eq!(total_gross, dec(required), "{line_items}");
        assert_eq!(total_net, dec(net), "{line_items}");
        assert_eq!(total_vat, dec(vat), "{line_items}");
        let items = line_items.as_array().unwrap();
        assert_eq!(items.len(), lines, "{line_items}");
        let taxed = items.last().unwrap();
        assert_eq!(taxed["vat_rate"], "19");
        assert_eq!(taxed["line_net"], "73.45");
        assert_eq!(taxed["line_vat"], "13.95");
        assert_eq!(taxed["line_gross"], "87.4");
    }
}

/// The advance invoice can bill the order's required prepayment (500 EUR of a
/// 669 EUR quote) instead of the quote positions: one "Anzahlung" line per VAT
/// group of the quote, split in proportion to the group gross, so the advance
/// is taxed like the services it pays for.
#[tokio::test]
async fn advance_invoice_bills_the_required_prepayment_as_anzahlung() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-prepayment-advance");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung_finance(
        &pool,
        order_id,
        "Organisation der Behandlung",
        550.0,
        0.0,
        false,
        "planned",
    )
    .await;
    seed_order_leistung_finance(
        &pool,
        order_id,
        "Dolmetscher",
        100.0,
        19.0,
        false,
        "planned",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap().to_string();
    let quote_number = quote["quote_number"].as_str().unwrap().to_string();
    assert_eq!(quote["total_gross"], "669");

    // The quote list offers the required prepayment as the advance amount.
    sqlx::query(
        "UPDATE orders SET prepayment_required = true, prepayment_amount = 1000 WHERE id = $1",
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "advance", "advance_basis": "prepayment" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["message"],
        "The required prepayment exceeds the quote total"
    );

    sqlx::query("UPDATE orders SET prepayment_amount = 500 WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, quotes) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes?order_id={order_id}&invoiceable=true"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{quotes}");
    assert_eq!(quotes[0]["order_prepayment_amount"], "500");
    assert_eq!(quotes[0]["order_prepayment_required"], true);

    // Only an advance bills the prepayment, and it takes no position selection.
    for payload in [
        json!({ "invoice_type": "interim", "advance_basis": "prepayment" }),
        json!({
            "invoice_type": "advance",
            "advance_basis": "prepayment",
            "line_items": [{ "line_index": 0, "quantity": "1" }]
        }),
    ] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/quotes/{quote_id}/invoices"),
            &billing_bearer,
            Some(payload),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }

    let (status, invoice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "advance", "advance_basis": "prepayment" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice}");
    assert_eq!(invoice["invoice_type"], "advance");
    let invoice_id = Uuid::parse_str(invoice["id"].as_str().unwrap()).unwrap();

    let (total_net, total_vat, total_gross, line_items): (
        rust_decimal::Decimal,
        rust_decimal::Decimal,
        rust_decimal::Decimal,
        Value,
    ) = sqlx::query_as(
        "SELECT total_net, total_vat, total_gross, line_items FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(total_gross, rust_decimal::Decimal::new(500, 0));
    // 550 of 669 gross is at 0 % VAT, 119 at 19 %: 411.06 + 88.94 (74.74 net + 14.20 VAT).
    assert_eq!(total_vat, rust_decimal::Decimal::new(1420, 2));
    assert_eq!(total_net, rust_decimal::Decimal::new(48580, 2));
    let lines = line_items.as_array().unwrap();
    assert_eq!(lines.len(), 2, "{line_items}");
    assert_eq!(lines[0]["vat_rate"], "0");
    assert_eq!(lines[0]["line_gross"], "411.06");
    assert_eq!(lines[1]["vat_rate"], "19");
    assert_eq!(lines[1]["line_gross"], "88.94");
    assert_eq!(lines[1]["line_vat"], "14.2");
    for line in lines {
        assert_eq!(line["source"], "advance_prepayment");
        assert!(
            line["description"]
                .as_str()
                .unwrap()
                .starts_with(&format!("Anzahlung gemäß Angebot {quote_number}")),
            "{line}"
        );
    }

    // The advance consumes no quote quantities: the final invoice still bills
    // every position.
    let allocations: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM invoice_order_line_allocations WHERE invoice_id = $1",
    )
    .bind(invoice_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(allocations, 0);
}

/// A new quote for an order closes the order's older open quotes: nothing more
/// can be invoiced from them, while an advance invoiced from the old quote stays
/// creditable against the new quote's final invoice (prepayments are
/// order-scoped). A quote settled by an active final invoice is left alone.
#[tokio::test]
async fn new_quote_supersedes_older_open_quotes_and_keeps_their_advance_creditable() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("quote-supersede");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    // 2.5 h interpreter planned (178.50 gross) and the organisation fee (119).
    let interpreter_line: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (order_id, description, quantity, unit_price, vat_rate, status)
           VALUES ($1, 'Dolmetscherleistung', 2.5, 60, 19, 'planned')
           RETURNING id"#,
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    seed_order_leistung(
        &pool,
        order_id,
        "Organisation der Behandlung",
        100.0,
        "approved",
    )
    .await;

    let first_quote = create_quote(&app, &pm_bearer, order_id).await;
    let first_quote_id = first_quote["id"].as_str().unwrap().to_string();
    assert_eq!(first_quote["superseded_quotes"], json!([]));

    // An advance from the first quote, 100 of it paid.
    let advance = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        &first_quote_id,
        "advance",
        "2026-10-15",
    )
    .await;
    let advance_id = advance["id"].as_str().unwrap().to_string();
    let (status, payment) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{advance_id}/payments"),
        &billing_bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": "100",
            "payment_method": "bank_transfer",
            "payment_reference": "ADVANCE-SUPERSEDE",
            "received_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "advance payment: {payment}");

    // The approved interpreter report replaced the planned 2.5 h by 1.5 h and a
    // completed appointment added a treatment-organisation service.
    sqlx::query("UPDATE order_leistungen SET quantity = 1.5, status = 'approved' WHERE id = $1")
        .bind(interpreter_line)
        .execute(&pool)
        .await
        .unwrap();
    seed_order_leistung(
        &pool,
        order_id,
        "Organisation der Behandlung (je 1 Arzt)",
        50.0,
        "approved",
    )
    .await;

    let second_quote = create_quote(&app, &pm_bearer, order_id).await;
    let second_quote_id = second_quote["id"].as_str().unwrap().to_string();
    assert_eq!(
        second_quote["superseded_quotes"],
        json!([{ "id": first_quote_id, "quote_number": first_quote["quote_number"] }])
    );

    let (status, first) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{first_quote_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "first quote: {first}");
    assert_eq!(first["status"], "superseded");
    assert_eq!(first["superseded_by_quote_id"], second_quote_id);
    assert_eq!(
        first["superseded_by_quote_number"],
        second_quote["quote_number"]
    );
    assert!(first["superseded_at"].is_string(), "first quote: {first}");
    // The advance issued from it stays on record.
    assert_eq!(first["active_invoice_types"], json!(["advance"]));

    // History is kept: the closed quote gets a superseded version snapshot.
    let (status, versions) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{first_quote_id}/versions"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "versions: {versions}");
    let versions = versions.as_array().unwrap();
    assert_eq!(versions.len(), 2, "versions: {versions:?}");
    assert_eq!(versions[0]["status"], "superseded");
    assert_eq!(versions[0]["change_reason"], "superseded");
    assert_eq!(versions[1]["status"], "draft");

    // Audited in the quote creation transaction.
    let (old_value, new_value, context): (Value, Value, Value) = sqlx::query_as(
        r#"SELECT old_value, new_value, context FROM audit_log
           WHERE action = 'supersede_quote' AND entity_id = $1"#,
    )
    .bind(Uuid::parse_str(&first_quote_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(old_value["status"], "draft");
    assert_eq!(new_value["status"], "superseded");
    assert_eq!(new_value["superseded_by_quote_id"], second_quote_id);
    assert_eq!(context["order_id"], order_id.to_string());
    let creation_context: Value = sqlx::query_scalar(
        "SELECT context FROM audit_log WHERE action = 'create_quote' AND entity_id = $1",
    )
    .bind(Uuid::parse_str(&second_quote_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        creation_context["superseded_quote_ids"],
        json!([first_quote_id])
    );

    // Nothing more can be invoiced from the superseded quote, on either path.
    for invoice_type in ["final", "interim", "advance"] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/quotes/{first_quote_id}/invoices"),
            &billing_bearer,
            Some(json!({ "invoice_type": invoice_type })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{invoice_type}: {body}"
        );
        assert!(
            body["message"].as_str().unwrap().contains("superseded"),
            "{invoice_type}: {body}"
        );
    }
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/billing-invoices"),
        &billing_bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": order_id,
            "quote_id": first_quote_id,
            "invoice_type": "interim",
            "external_invoice_ids": [],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // Only the new quote is offered for invoicing.
    let (status, invoiceable) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes?order_id={order_id}&invoiceable=true"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{invoiceable}");
    let invoiceable_ids = invoiceable
        .as_array()
        .unwrap()
        .iter()
        .map(|quote| quote["id"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(invoiceable_ids, vec![second_quote_id.clone()]);
    let (status, superseded_list) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes?order_id={order_id}&status=superseded"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{superseded_list}");
    assert_eq!(superseded_list.as_array().unwrap().len(), 1);
    assert_eq!(superseded_list[0]["id"], first_quote_id);

    // 'superseded' is terminal and set only by the system.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{first_quote_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "accepted" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{second_quote_id}/status"),
        &pm_bearer,
        Some(json!({ "status": "superseded" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // Final invoice from the new quote (1.5 h 107.10 + 119 + 59.50), and the
    // advance paid against the old quote is credited to it when it is released.
    let final_invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        &second_quote_id,
        "final",
        "2026-10-31",
    )
    .await;
    assert_money_close(
        final_invoice["total_gross"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap(),
        285.60,
    );
    let applied = &final_invoice;
    assert_eq!(
        applied["prepayment_allocations"][0]["advance_invoice_id"], advance_id,
        "apply advance: {applied}"
    );
    assert_money_close(
        applied["prepayment_applied_amount"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap(),
        100.0,
    );
    assert_money_close(
        applied["balance_due"].as_str().unwrap().parse().unwrap(),
        185.60,
    );

    // Pricing the order again leaves the quote settled by its final invoice
    // (and the already superseded one) as they are.
    seed_order_leistung(&pool, order_id, "Nachbetreuung", 40.0, "approved").await;
    let third_quote = create_quote(&app, &pm_bearer, order_id).await;
    assert_eq!(third_quote["superseded_quotes"], json!([]));
    let statuses: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, status FROM quotes WHERE order_id = $1 ORDER BY created_at, id")
            .bind(order_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    let status_of = |id: &str| {
        statuses
            .iter()
            .find(|(quote_id, _)| quote_id.to_string() == id)
            .map(|(_, status)| status.clone())
            .unwrap()
    };
    assert_eq!(status_of(&first_quote_id), "superseded");
    assert_eq!(status_of(&second_quote_id), "draft");
    assert_eq!(status_of(third_quote["id"].as_str().unwrap()), "draft");

    // Cash belongs to the quote whose invoices received it (QA D-23): the new
    // quote has none, the advance money moved with its allocation to the
    // quote of the final invoice.
    assert_eq!(third_quote["paid_amount"], "0", "{third_quote}");
    assert!(third_quote["paid_at"].is_null(), "{third_quote}");
    for (quote_id, paid) in [(&first_quote_id, "0"), (&second_quote_id, "100")] {
        let (status, quote) = json_request(
            &app,
            "GET",
            &format!("/api/v1/quotes/{quote_id}"),
            &billing_bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{quote}");
        assert_eq!(quote["paid_amount"], paid, "{quote}");
    }

    // The final invoice bills the whole service: what the superseded quote's
    // advance asked for beyond the 100 paid is closed by a credit note
    // (QA D-56), so the patient is asked only once.
    let (status, advance_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{advance_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{advance_detail}");
    assert_eq!(advance_detail["balance_due"], "0", "{advance_detail}");
    assert_eq!(advance_detail["status"], "paid", "{advance_detail}");
    assert_eq!(
        advance_detail["adjusted_total_gross"], "100",
        "{advance_detail}"
    );
}

fn line_index_by_description(line_items: &Value, description: &str) -> usize {
    line_items
        .as_array()
        .unwrap()
        .iter()
        .position(|line| line["description"] == description)
        .unwrap_or_else(|| panic!("no line {description}: {line_items}"))
}

async fn pay_invoice_in_full(
    app: &axum::Router,
    bearer: &str,
    invoice_id: &str,
    reference: &str,
) -> Value {
    let (status, invoice) = json_request(
        app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{invoice}");
    let (status, payment) = json_request(
        app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/payments"),
        bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": invoice["balance_due"],
            "payment_method": "bank_transfer",
            "payment_reference": reference,
            "received_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{reference}: {payment}");
    invoice
}

/// A settlement invoice deducts the paid advance with its VAT per rate and
/// names the advance invoice (§ 14 Abs. 5 Satz 2 UStG, D-12), and the cash
/// ledger books the settlement's payment on what remains of each category
/// after the advance (D-16): over the order, advance + interim + final
/// invoice with a credit note, pass-through revenue and VAT match what was
/// invoiced.
#[tokio::test]
async fn settlement_invoice_deducts_the_advance_and_the_ledger_matches_the_invoices() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("settlement-advance");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"UPDATE patients
           SET address_street = 'Hauptstraße 1', address_zip = '80331',
               address_city = 'München', address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();
    seed_agency_invoice_settings(&pool, admin_id).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    // Medical care at 0 %, two interpreter services at 19 % and a clinic
    // invoice passed through: 550 + 119 + 238 + 300 = 1,207 gross.
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    for (description, price, vat_rate, passthrough) in [
        ("Organisation der Behandlung", 550.0, 0.0, false),
        ("Dolmetscher", 100.0, 19.0, false),
        ("Dolmetscher Nachtermin", 200.0, 19.0, false),
        ("Klinikrechnung", 300.0, 0.0, true),
    ] {
        seed_order_leistung_finance(
            &pool,
            order_id,
            description,
            price,
            vat_rate,
            passthrough,
            "approved",
        )
        .await;
    }
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap().to_string();
    let quote_lines: Value =
        sqlx::query_scalar("SELECT line_items FROM quotes WHERE id = $1::uuid")
            .bind(&quote_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    // Advance for the required prepayment of 300 (within what the final bills
    // per VAT group, money QA 2026-11-15), split over the quote's VAT
    // groups, paid in full.
    sqlx::query(
        "UPDATE orders SET prepayment_required = true, prepayment_amount = 300 WHERE id = $1",
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, advance) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "advance", "advance_basis": "prepayment" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{advance}");
    let advance_id = advance["id"].as_str().unwrap().to_string();
    let advance = release_invoice(&app, &billing_bearer, &advance_id).await;
    let advance_number = advance["invoice_number"].as_str().unwrap().to_string();
    pay_invoice_in_full(&app, &billing_bearer, &advance_id, "ADVANCE").await;
    let advance_lines: Value =
        sqlx::query_scalar("SELECT line_items FROM invoices WHERE id = $1::uuid")
            .bind(&advance_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    // Printed with two decimals ("23,61"); stored trimmed ("23.61", "14.2").
    let advance_vat = advance_lines
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["vat_rate"] == "19")
        .map(|line| {
            format!(
                "{:.2}",
                rust_decimal::Decimal::from_str_exact(line["line_vat"].as_str().unwrap()).unwrap()
            )
        })
        .unwrap();

    // Interim invoice for the second interpreter service, paid.
    let (status, interim) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({
            "invoice_type": "interim",
            "line_items": [{
                "line_index": line_index_by_description(&quote_lines, "Dolmetscher Nachtermin"),
                "quantity": 1
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{interim}");
    let interim_id = interim["id"].as_str().unwrap().to_string();
    release_invoice(&app, &billing_bearer, &interim_id).await;
    pay_invoice_in_full(&app, &billing_bearer, &interim_id, "INTERIM").await;

    // Final invoice for the rest (550 + 119 + 300): releasing it credits the
    // advance.
    let (status, final_invoice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{final_invoice}");
    let final_id = final_invoice["id"].as_str().unwrap().to_string();
    let released = release_invoice(&app, &billing_bearer, &final_id).await;
    assert_eq!(released["total_gross"], "969", "{released}");
    assert_eq!(released["prepayment_applied_amount"], "300", "{released}");

    // The issued document names the advance invoice and deducts its VAT.
    let (status, _, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{final_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    let advance_date = gmed_server::app_time::today()
        .format("%d.%m.%Y")
        .to_string();
    assert!(
        text.contains(&format!(
            "Anzahlungsrechnung {advance_number} vom {advance_date}"
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!("-{} €", advance_vat.replace('.', ","))),
        "advance VAT {advance_vat}: {text}"
    );
    assert!(text.contains("Verbleibender Zahlbetrag"), "{text}");
    assert!(text.contains("669,00 €"), "{text}");
    // The advance (386) and the interim invoice (380) as e-invoices too.
    let advance_xml = einvoice_xml(&app, &billing_bearer, &advance_id, "advance").await;
    assert!(
        advance_xml.contains("<ram:TypeCode>386</ram:TypeCode>"),
        "{advance_xml}"
    );
    // The 19 % breakdown states the VAT the advance invoice stores and prints.
    assert!(
        advance_xml.contains(&format!(
            "<ram:CalculatedAmount>{advance_vat}</ram:CalculatedAmount>"
        )),
        "{advance_vat}: {advance_xml}"
    );
    let interim_xml = einvoice_xml(&app, &billing_bearer, &interim_id, "interim").await;
    assert!(
        interim_xml.contains("<ram:TypeCode>380</ram:TypeCode>"),
        "{interim_xml}"
    );
    let xml = einvoice_xml(&app, &billing_bearer, &final_id, "final-with-advance").await;
    assert!(
        xml.contains(&format!(
            "<ram:InvoiceReferencedDocument><ram:IssuerAssignedID>{advance_number}</ram:IssuerAssignedID>"
        )),
        "{xml}"
    );
    assert!(xml.contains("<ram:GrandTotalAmount>969.00</ram:GrandTotalAmount><ram:TotalPrepaidAmount>300.00</ram:TotalPrepaidAmount><ram:DuePayableAmount>669.00</ram:DuePayableAmount>"), "{xml}");
    // BT-110 is the VAT the invoice stores (sum of its lines).
    let total_vat = format!(
        "{:.2}",
        rust_decimal::Decimal::from_str_exact(released["total_vat"].as_str().unwrap()).unwrap()
    );
    assert!(
        xml.contains(&format!(
            r#"<ram:TaxTotalAmount currencyID="EUR">{total_vat}</ram:TaxTotalAmount>"#
        )),
        "{total_vat}: {xml}"
    );
    // BT-9 is the printed «Zahlbar bis».
    let due_date = chrono::NaiveDate::parse_from_str(
        released["due_date"].as_str().unwrap_or_default(),
        "%Y-%m-%d",
    )
    .unwrap();
    assert!(
        text.contains(&due_date.format("%d.%m.%Y").to_string()),
        "{text}"
    );
    assert!(
        xml.contains(&format!(
            "<ram:DueDateDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:DueDateDateTime>",
            due_date.format("%Y%m%d")
        )),
        "{xml}"
    );
    assert!(
        xml.contains("Abzüglich geleisteter Anzahlungen (§ 14 Abs. 5 Satz 2 UStG)"),
        "{xml}"
    );

    // Credit note for half of the first interpreter service (59.50, 9.50
    // VAT), then the rest of the final invoice is paid.
    let final_lines: Value =
        sqlx::query_scalar("SELECT line_items FROM invoices WHERE id = $1::uuid")
            .bind(&final_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let (status, credit) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{final_id}/credit-notes"),
        &billing_bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{
                "line_index": line_index_by_description(&final_lines, "Dolmetscher"),
                "amount_gross": "59.50"
            }],
            "reason": "Termin verkürzt",
            "issued_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{credit}");
    assert_eq!(credit["amount_vat"], "9.5", "{credit}");
    // The final now bills 59,50 at 19 %, but deducted 118,08 of the
    // advance's 19 % share there: the credit note releases the 58,58 the
    // category no longer bills (QA 2026-11-16, fix-81 open item); the
    // advance closes that rest and its money is set off against what the
    // same final still asks (owner 2026-11-17, QA3 B S1-2), not refunded.
    assert_eq!(credit["released_prepayment_gross"], "58.58", "{credit}");
    let paid = pay_invoice_in_full(&app, &billing_bearer, &final_id, "FINAL").await;
    assert_eq!(paid["balance_due"], "609.5", "{paid}");
    let (status, advance) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{advance_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{advance}");
    assert_eq!(advance["refundable_cash_amount"], "0", "{advance}");

    // Over the order, the ledger books what was invoiced: 238 + 909.50 gross,
    // the 300 pass-through cost once, and 38 + 9.50 VAT, though the advance
    // (booked with its own split) paid part of each.
    let booked: Vec<(String, rust_decimal::Decimal, rust_decimal::Decimal)> = sqlx::query_as(
        r#"SELECT category, SUM(amount_gross), SUM(amount_vat)
           FROM accounting_entries
           WHERE order_id = $1 AND direction = 'income'
           GROUP BY category
           ORDER BY category"#,
    )
    .bind(order_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let category = |name: &str| {
        booked
            .iter()
            .find(|(category, ..)| category == name)
            .map(|(_, gross, vat)| (*gross, *vat))
            .unwrap_or_default()
    };
    let dec = |raw: &str| rust_decimal::Decimal::from_str_exact(raw).unwrap();
    assert_eq!(
        category("cost_passthrough_revenue"),
        (dec("300.00"), dec("0.00")),
        "{booked:?}"
    );
    assert_eq!(category("patient_credit").0, dec("0"), "{booked:?}");
    assert_eq!(
        booked
            .iter()
            .map(|(_, gross, _)| *gross)
            .sum::<rust_decimal::Decimal>(),
        dec("1147.50"),
        "{booked:?}"
    );
    assert_eq!(
        booked
            .iter()
            .map(|(_, _, vat)| *vat)
            .sum::<rust_decimal::Decimal>(),
        dec("47.50"),
        "{booked:?}"
    );
    // The invoices' own VAT after credit notes, for the same comparison.
    let invoiced_vat: rust_decimal::Decimal = sqlx::query_scalar(
        r#"SELECT SUM(invoice.total_vat) - COALESCE(SUM((
                      SELECT SUM(CASE WHEN credit.transaction_type = 'credit_note'
                                      THEN credit.amount_vat ELSE -credit.amount_vat END)
                      FROM invoice_credit_note_transactions credit
                      WHERE credit.invoice_id = invoice.id
                  )), 0)
           FROM invoices invoice
           WHERE invoice.order_id = $1 AND invoice.invoice_type <> 'advance'"#,
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(invoiced_vat, dec("47.50"));
}

/// Advances are credited only against released invoices. A draft offers no
/// advance and refuses one with a message saying why, instead of a balance
/// conflict. Releasing the draft dates the invoice.
async fn create_draft_invoice(app: &axum::Router, bearer: &str, quote_id: &str) -> Value {
    let (status, draft) = json_request(
        app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        bearer,
        Some(json!({ "invoice_type": "interim", "line_items": [{ "line_index": 0, "quantity": 1 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    draft
}

async fn post_invoice_status(
    app: &axum::Router,
    bearer: &str,
    invoice_id: &str,
    body: Value,
) -> (StatusCode, Value) {
    json_request(
        app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        bearer,
        Some(body),
    )
    .await
}

fn invoice_counter_suffix(number: &str) -> i64 {
    number.rsplit('-').next().unwrap().parse().unwrap()
}

async fn set_system_setting(pool: &PgPool, key: &str, value: &str) {
    sqlx::query(
        r#"INSERT INTO system_settings (key, value, description)
           VALUES ($1, to_jsonb($2::text), $1)
           ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value"#,
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await
    .unwrap();
}

/// § 14 Abs. 4 Nr. 2 UStG: an invoice names the issuer's Steuernummer or
/// USt-IdNr. While both settings are empty a draft can be prepared but not
/// released (no number is consumed); either one of them is enough.
#[tokio::test]
async fn invoice_release_requires_the_issuer_tax_registration() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("issuer-tax-registration");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let sales_id = seed_user(&pool, &tag, "sales").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    sqlx::query(
        r#"INSERT INTO order_leistungen (order_id, description, quantity, unit_price, vat_rate, status)
           VALUES ($1, 'Dolmetscherstunden', 2, 95, 19, 'approved')"#,
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    // An invoice issued while the Steuernummer is set keeps it (QA D2-09).
    let issued_order = seed_order(&pool, patient_id, admin_id, &format!("{tag}-issued")).await;
    sqlx::query(
        r#"INSERT INTO order_leistungen (order_id, description, quantity, unit_price, vat_rate, status)
           VALUES ($1, 'Organisation', 1, 100, 19, 'approved')"#,
    )
    .bind(issued_order)
    .execute(&pool)
    .await
    .unwrap();
    let issued_quote = create_quote(&app, &pm_bearer, issued_order).await;
    let issued_draft =
        create_draft_invoice(&app, &billing_bearer, issued_quote["id"].as_str().unwrap()).await;
    let issued_id = issued_draft["id"].as_str().unwrap().to_string();
    release_invoice(&app, &billing_bearer, &issued_id).await;
    let issued_snapshot: Value =
        sqlx::query_scalar("SELECT issuer_tax_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&issued_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let issued_tax_number = issued_snapshot["tax_number"].as_str().map(str::to_string);
    assert!(issued_tax_number.is_some(), "{issued_snapshot}");
    let credit_note = |reason: &str| {
        json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": "10",
            "reason": reason,
            "issued_on": gmed_server::app_time::today().to_string(),
        })
    };

    set_system_setting(&pool, "agency_tax_number", "").await;
    set_system_setting(&pool, "agency_vat_id", "  ").await;

    // A credit note names the issuer as well: not issued without it.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{issued_id}/credit-notes"),
        &billing_bearer,
        Some(credit_note("Kulanz ohne Steuernummer")),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "issuer_tax_registration_missing", "{body}");
    let credits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM invoice_credit_note_transactions WHERE invoice_id = $1::uuid",
    )
    .bind(&issued_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(credits, 0);

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/invoices/issuer-tax-registration",
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["configured"], false);
    let (status, _) = json_request(
        &app,
        "GET",
        "/api/v1/invoices/issuer-tax-registration",
        &auth_header_for(sales_id, "sales"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The draft is still possible and warns before the release.
    let draft = create_draft_invoice(&app, &billing_bearer, quote_id).await;
    let draft_id = draft["id"].as_str().unwrap().to_string();
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{draft_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert!(
        detail["release_checks"]["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| warning["code"] == "issuer_tax_registration_missing"),
        "{detail}"
    );

    let counter_before: i64 = sqlx::query_scalar("SELECT last_value FROM invoice_number_counter")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (status, body) = post_invoice_status(
        &app,
        &billing_bearer,
        &draft_id,
        json!({ "status": "sent" }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "issuer_tax_registration_missing", "{body}");
    let (status_after, number_after): (String, Option<String>) =
        sqlx::query_as("SELECT status, invoice_number FROM invoices WHERE id = $1::uuid")
            .bind(&draft_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status_after, "draft");
    assert!(number_after.is_none());
    let counter_after: i64 = sqlx::query_scalar("SELECT last_value FROM invoice_number_counter")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(counter_after, counter_before, "no number is consumed");

    // The USt-IdNr. alone is enough.
    set_system_setting(&pool, "agency_vat_id", "DE123456789").await;
    let (_, body) = json_request(
        &app,
        "GET",
        "/api/v1/invoices/issuer-tax-registration",
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(body["configured"], true);
    let released = release_invoice(&app, &billing_bearer, &draft_id).await;
    assert!(
        released["invoice_number"]
            .as_str()
            .is_some_and(|number| number.starts_with("INV-")),
        "{released}"
    );

    // The credit note keeps the registration of its own issue; the invoice
    // issued earlier keeps the Steuernummer it was released with.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{issued_id}/credit-notes"),
        &billing_bearer,
        Some(credit_note("Kulanz mit USt-IdNr.")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let credit_snapshot: Value = sqlx::query_scalar(
        "SELECT issuer_tax_snapshot FROM invoice_credit_note_transactions WHERE invoice_id = $1::uuid",
    )
    .bind(&issued_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        credit_snapshot["vat_id"], "DE123456789",
        "{credit_snapshot}"
    );
    let still: Value =
        sqlx::query_scalar("SELECT issuer_tax_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&issued_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        still["tax_number"].as_str().map(str::to_string),
        issued_tax_number
    );
    // Issued registrations never change.
    let changed =
        sqlx::query("UPDATE invoices SET issuer_tax_snapshot = '{}'::jsonb WHERE id = $1::uuid")
            .bind(&issued_id)
            .execute(&pool)
            .await;
    assert!(changed.is_err(), "the release snapshot is frozen");
    let snapshot_of_new: Value =
        sqlx::query_scalar("SELECT issuer_tax_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&draft_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(snapshot_of_new["vat_id"], "DE123456789");
}

/// A tax profile's VAT rate lies between 0 and 100 %; the VAT mapping of the
/// catalogue shows the rate a new order line is billed with (the price
/// version valid today), not an outdated catalog rate.
#[tokio::test]
async fn tax_profile_vat_rate_is_bounded_and_catalog_shows_the_billed_rate() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("tax-profile-range");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing = auth_header_for(billing_id, "billing");
    let profile_key = format!("qa_{}", Uuid::new_v4().simple());
    let body = |vat_rate: Value| {
        json!({
            "profile_key": profile_key,
            "name": "Ermäßigter Satz",
            "vat_rate": vat_rate,
            "vat_category": "standard",
            "is_active": true
        })
    };
    for invalid in [json!(150), json!(-1), json!(100.01)] {
        let (status, response) = json_request(
            &app,
            "POST",
            "/api/v1/tax-profiles",
            &billing,
            Some(body(invalid.clone())),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{invalid}: {response}"
        );
        assert_eq!(response["error"], "vat_rate_out_of_range", "{response}");
    }
    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/tax-profiles",
        &billing,
        Some(body(json!(7))),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let profile_id = created["id"].as_str().unwrap().to_string();
    let (status, response) = json_request(
        &app,
        "POST",
        &format!("/api/v1/tax-profiles/{profile_id}"),
        &billing,
        Some(body(json!(150))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{response}");
    let (status, response) = json_request(
        &app,
        "POST",
        &format!("/api/v1/tax-profiles/{profile_id}"),
        &billing,
        Some(body(json!(100))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");

    // Catalog rate 19 % replaced by a 0 % price version: the mapping shows 0 %.
    let catalog_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO agency_service_catalog (
               service_key, service_name, unit_label, unit_price, currency,
               vat_rate, is_active, valid_from, created_by
           ) VALUES ($1, 'Organisation der Behandlung', 'case', 550, 'EUR', 19,
                     true, DATE '2020-01-01', $2)
           RETURNING id"#,
    )
    .bind(format!("treatment-{tag}"))
    .bind(billing_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO agency_service_price_versions (
               agency_service_id, name, unit_price, currency, vat_rate, valid_from, created_by
           ) VALUES ($1, 'Organisation 2020', 550, 'EUR', 0, DATE '2020-01-01', $2)"#,
    )
    .bind(catalog_id)
    .bind(billing_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, catalog) =
        json_request(&app, "GET", "/api/v1/tax-profiles/catalog", &billing, None).await;
    assert_eq!(status, StatusCode::OK, "{catalog}");
    let row = catalog
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["catalog_id"] == catalog_id.to_string())
        .expect("catalog row");
    assert_eq!(row["vat_rate"], "19", "{row}");
    assert_eq!(row["effective_vat_rate"], "0", "{row}");
}

/// Drafts carry no number; release numbers them from a gapless counter, dates
/// them, needs a due date on or after the invoice date and is final: no way
/// back to draft, no new due date, no new payer. A draft cancelled before
/// release consumes no number and never reaches the patient.
#[tokio::test]
async fn invoices_are_numbered_on_release_and_stay_released() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-numbering");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let patient_bearer = auth_header_for(patient_user_id, "patient");

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    sqlx::query(
        r#"INSERT INTO order_leistungen (order_id, description, quantity, unit_price, vat_rate, status)
           VALUES ($1, 'Dolmetscherstunden', 4, 50, 19, 'approved')"#,
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    // A draft cancelled before release: no number, invisible to the patient.
    let cancelled = create_draft_invoice(&app, &billing_bearer, quote_id).await;
    let cancelled_id = cancelled["id"].as_str().unwrap().to_string();
    assert!(cancelled["invoice_number"].is_null(), "{cancelled}");
    let (status, body) = post_invoice_status(
        &app,
        &billing_bearer,
        &cancelled_id,
        json!({ "status": "cancelled" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["invoice_number"].is_null(), "{body}");
    assert!(body["released_at"].is_null(), "{body}");

    let counter_before: i64 = sqlx::query_scalar("SELECT last_value FROM invoice_number_counter")
        .fetch_one(&pool)
        .await
        .unwrap();

    let first = create_draft_invoice(&app, &billing_bearer, quote_id).await;
    let first_id = first["id"].as_str().unwrap().to_string();
    assert!(first["invoice_number"].is_null());

    // Due date before the invoice date: refused, and no number is consumed.
    let yesterday = (gmed_server::app_time::today() - chrono::Duration::days(1)).to_string();
    let (status, body) = post_invoice_status(
        &app,
        &billing_bearer,
        &first_id,
        json!({ "status": "sent", "due_date": yesterday }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    // A draft goes to settlement only through release.
    let (status, body) = post_invoice_status(
        &app,
        &billing_bearer,
        &first_id,
        json!({ "status": "overdue" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // Released without a due date: numbered, dated today, due in 14 days.
    let released = release_invoice(&app, &billing_bearer, &first_id).await;
    let first_number = released["invoice_number"].as_str().unwrap().to_string();
    assert!(first_number.starts_with("INV-"), "{released}");
    assert_eq!(invoice_counter_suffix(&first_number), counter_before + 1);
    assert!(released["released_at"].is_string(), "{released}");
    let (issued_on, due_on): (chrono::NaiveDate, chrono::NaiveDate) = sqlx::query_as(
        r#"SELECT (issued_at AT TIME ZONE 'Europe/Berlin')::date, due_date
           FROM invoices WHERE id = $1::uuid"#,
    )
    .bind(&first_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(due_on, issued_on + chrono::Duration::days(14));

    // No way back to draft, no new due date, no new payer.
    let (status, body) = post_invoice_status(
        &app,
        &billing_bearer,
        &first_id,
        json!({ "status": "draft" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let later = (due_on + chrono::Duration::days(30)).to_string();
    let (status, body) = post_invoice_status(
        &app,
        &billing_bearer,
        &first_id,
        json!({ "status": "sent", "due_date": later }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, body) = post_invoice_status(
        &app,
        &billing_bearer,
        &first_id,
        json!({ "status": "sent", "due_date": due_on.to_string() }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{first_id}/payer"),
        &billing_bearer,
        Some(json!({ "payer_contact_name": "Late Payer" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // The database refuses the same, whatever the path.
    let db_error = sqlx::query("UPDATE invoices SET status = 'draft' WHERE id = $1::uuid")
        .bind(&first_id)
        .execute(&pool)
        .await
        .unwrap_err();
    assert!(
        db_error.to_string().contains("cannot return to draft"),
        "{db_error}"
    );
    let db_error = sqlx::query("UPDATE invoices SET invoice_number = 'INV-X' WHERE id = $1::uuid")
        .bind(&first_id)
        .execute(&pool)
        .await
        .unwrap_err();
    assert!(
        db_error.to_string().contains("keeps its invoice number"),
        "{db_error}"
    );

    // The next release takes the next number: the cancelled draft left no gap.
    let second = create_draft_invoice(&app, &billing_bearer, quote_id).await;
    let second_id = second["id"].as_str().unwrap().to_string();
    let due = (gmed_server::app_time::today() + chrono::Duration::days(7)).to_string();
    let (status, second_released) = post_invoice_status(
        &app,
        &billing_bearer,
        &second_id,
        json!({ "status": "sent", "due_date": due }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second_released}");
    assert_eq!(second_released["due_date"], due);
    assert_eq!(
        invoice_counter_suffix(second_released["invoice_number"].as_str().unwrap()),
        counter_before + 2
    );

    // A draft numbered before this rule keeps its number on release.
    let legacy = create_draft_invoice(&app, &billing_bearer, quote_id).await;
    let legacy_id = legacy["id"].as_str().unwrap().to_string();
    let legacy_number = format!("INV-LEGACY-{tag}");
    sqlx::query("UPDATE invoices SET invoice_number = $2 WHERE id = $1::uuid")
        .bind(&legacy_id)
        .bind(&legacy_number)
        .execute(&pool)
        .await
        .unwrap();
    let legacy_released = release_invoice(&app, &billing_bearer, &legacy_id).await;
    assert_eq!(legacy_released["invoice_number"], legacy_number);
    let counter_after: i64 = sqlx::query_scalar("SELECT last_value FROM invoice_number_counter")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(counter_after, counter_before + 2);

    // The portal shows the issued invoices only.
    let (status, portal) =
        json_request(&app, "GET", "/api/v1/me/invoices", &patient_bearer, None).await;
    assert_eq!(status, StatusCode::OK, "{portal}");
    let portal_ids = portal
        .as_array()
        .unwrap()
        .iter()
        .map(|invoice| invoice["id"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert!(portal_ids.contains(&first_id), "{portal}");
    assert!(!portal_ids.contains(&cancelled_id), "{portal}");
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/me/invoices/{cancelled_id}"),
        &patient_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn draft_invoice_offers_no_advance_and_is_dated_on_release() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("advance-draft-target");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Organisation", 100.0, "approved").await;
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap().to_string();

    let advance = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        &quote_id,
        "advance",
        "2026-10-15",
    )
    .await;
    let advance_id = advance["id"].as_str().unwrap().to_string();
    let (status, payment) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{advance_id}/payments"),
        &billing_bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": "50",
            "payment_method": "bank_transfer",
            "received_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "advance payment: {payment}");

    let (status, draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "final draft: {draft}");
    let draft_id = draft["id"].as_str().unwrap().to_string();
    assert_eq!(draft["status"], "draft");
    assert_eq!(draft["available_prepayments"], json!([]));

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{draft_id}/prepayment-allocations"),
        &billing_bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "advance_invoice_id": advance_id,
            "amount_gross": "50",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body["message"].as_str().unwrap().contains("released"),
        "{body}"
    );

    // The draft was prepared ten days ago; the invoice is dated when released.
    sqlx::query("UPDATE invoices SET issued_at = now() - interval '10 days' WHERE id = $1::uuid")
        .bind(&draft_id)
        .execute(&pool)
        .await
        .unwrap();
    // Releasing the final invoice credits the paid advance automatically.
    let released = release_invoice(&app, &billing_bearer, &draft_id).await;
    assert_eq!(released["prepayment_applied_amount"], "50", "{released}");
    assert_eq!(
        released["prepayment_allocations"][0]["advance_invoice_id"], advance_id,
        "{released}"
    );
    assert_eq!(released["available_prepayments"], json!([]), "{released}");
    let issued_recently: bool = sqlx::query_scalar(
        "SELECT issued_at > now() - interval '1 hour' FROM invoices WHERE id = $1::uuid",
    )
    .bind(&draft_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(issued_recently, "release must date the invoice");
}

/// A service partly invoiced from a quote stays on the order's next quote with
/// its full quantity (only fully invoiced services leave the quotable lines).
/// The replacing quote may bill only what was not invoiced yet: 10 h
/// delivered, 4 h invoiced from the first quote, 6 h left on the second.
#[tokio::test]
async fn replacing_quote_does_not_bill_hours_already_invoiced_from_the_superseded_quote() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("quote-supersede-partial");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let hours_line: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (order_id, description, quantity, unit_price, vat_rate, status)
           VALUES ($1, 'Patientenbetreuung (Stunden)', 10, 95, 19, 'approved')
           RETURNING id"#,
    )
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let first_quote = create_quote(&app, &pm_bearer, order_id).await;
    let first_quote_id = first_quote["id"].as_str().unwrap().to_string();
    let (status, interim) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{first_quote_id}/invoices"),
        &billing_bearer,
        Some(json!({
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": "4" }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "interim: {interim}");
    release_invoice(&app, &billing_bearer, interim["id"].as_str().unwrap()).await;

    // Partly invoiced, so the service is still quotable and the new quote
    // lists all 10 h again.
    let second_quote = create_quote(&app, &pm_bearer, order_id).await;
    let second_quote_id = second_quote["id"].as_str().unwrap().to_string();
    assert_eq!(
        second_quote["superseded_quotes"][0]["id"], first_quote_id,
        "{second_quote}"
    );
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{second_quote_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let line = &detail["line_items"][0];
    assert_eq!(line["source_order_leistung_id"], hours_line.to_string());
    assert_money_close(line["quantity"].as_str().unwrap().parse().unwrap(), 10.0);
    assert_money_close(
        line["invoiced_quantity"].as_str().unwrap().parse().unwrap(),
        4.0,
    );
    assert_money_close(
        line["remaining_quantity"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap(),
        6.0,
    );

    // Billing the 4 invoiced hours a second time is refused.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{second_quote_id}/invoices"),
        &billing_bearer,
        Some(json!({
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": "10" }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // The final invoice settles the remaining 6 h: 570.00 + 108.30 VAT.
    let final_invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        &second_quote_id,
        "final",
        "2026-10-31",
    )
    .await;
    assert_money_close(
        final_invoice["total_gross"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap(),
        678.30,
    );
    let service_status: String =
        sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = $1")
            .bind(hours_line)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(service_status, "invoiced");

    // The database enforces the same limit for any allocation of the service.
    let extra_invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
               quote_id, order_id, patient_id, invoice_number, invoice_type, status,
               total_net, total_vat, total_gross, line_items, created_by
           ) VALUES ($1::uuid, $2, $3, $4, 'interim', 'draft', 95, 18.05, 113.05, '[]'::jsonb, $5)
           RETURNING id"#,
    )
    .bind(&second_quote_id)
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-{tag}-EXTRA"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let over_allocation = sqlx::query(
        r#"INSERT INTO invoice_order_line_allocations (
               invoice_id, quote_id, quote_line_index, order_leistung_id, quantity,
               description_snapshot, unit_price_net_snapshot, vat_rate_snapshot,
               amount_net_snapshot, amount_vat_snapshot, amount_gross_snapshot
           ) VALUES ($1, $2::uuid, 0, $3, 1, 'Patientenbetreuung (Stunden)', 95, 19, 95, 18.05, 113.05)"#,
    )
    .bind(extra_invoice_id)
    .bind(&second_quote_id)
    .bind(hours_line)
    .execute(&pool)
    .await;
    assert!(
        over_allocation.is_err(),
        "an allocation beyond the delivered hours must be refused"
    );
}

#[tokio::test]
async fn invoice_detail_includes_supporting_documents_for_cost_passthrough_line_items() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-supporting-doc");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let supporting_document_id = Uuid::new_v4();
    seed_supporting_document(
        &pool,
        supporting_document_id,
        patient_id,
        order_id,
        admin_id,
        "Clinic receipt",
        "receipt.pdf",
    )
    .await;

    let leistung_id = seed_order_leistung_finance(
        &pool,
        order_id,
        "Clinic passthrough",
        80.0,
        0.0,
        true,
        "approved",
    )
    .await;
    sqlx::query("UPDATE order_leistungen SET external_document_id = $2 WHERE id = $1")
        .bind(leistung_id)
        .bind(supporting_document_id)
        .execute(&pool)
        .await
        .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_id,
        "final",
        "2026-05-31",
    )
    .await;
    let invoice_id = invoice["id"].as_str().unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let line_items = body["line_items"].as_array().expect("line items array");
    assert_eq!(line_items.len(), 1);
    assert_eq!(
        line_items[0]["external_document_id"],
        supporting_document_id.to_string()
    );

    let supporting_documents = body["supporting_documents"]
        .as_array()
        .expect("supporting documents array");
    assert_eq!(supporting_documents.len(), 1);
    assert_eq!(
        supporting_documents[0]["id"],
        supporting_document_id.to_string()
    );
    assert_eq!(supporting_documents[0]["auto_name"], "Clinic receipt");
    assert_eq!(supporting_documents[0]["original_filename"], "receipt.pdf");
    assert_eq!(supporting_documents[0]["art"], "receipt");
    assert_eq!(supporting_documents[0]["category"], "payment");
}

#[tokio::test]
async fn paid_invoice_marks_linked_financial_supporting_documents_reimbursed() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-doc-reimbursed");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let supporting_document_id = Uuid::new_v4();
    seed_supporting_document(
        &pool,
        supporting_document_id,
        patient_id,
        order_id,
        admin_id,
        "Clinic paid receipt",
        "paid-receipt.pdf",
    )
    .await;

    let leistung_id = seed_order_leistung_finance(
        &pool,
        order_id,
        "Clinic passthrough with receipt",
        80.0,
        0.0,
        true,
        "approved",
    )
    .await;
    sqlx::query("UPDATE order_leistungen SET external_document_id = $2 WHERE id = $1")
        .bind(leistung_id)
        .bind(supporting_document_id)
        .execute(&pool)
        .await
        .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_id,
        "final",
        "2026-05-31",
    )
    .await;
    let invoice_id = invoice["id"].as_str().unwrap();
    let total_gross: f64 = invoice["total_gross"].as_str().unwrap().parse().unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({
            "status": "paid",
            "paid_amount": total_gross
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "invoice status body: {:?}", body);
    assert_eq!(body["status"], "paid");

    let row = sqlx::query(
        "SELECT financial_status, access_category, payment_date, payment_method
         FROM documents
         WHERE id = $1",
    )
    .bind(supporting_document_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let financial_status: Option<String> = row.try_get("financial_status").unwrap();
    let access_category: Option<String> = row.try_get("access_category").unwrap();
    let payment_date: Option<chrono::NaiveDate> = row.try_get("payment_date").unwrap();
    let payment_method: Option<String> = row.try_get("payment_method").unwrap();

    assert_eq!(financial_status.as_deref(), Some("reimbursed"));
    assert_eq!(access_category.as_deref(), Some("financial"));
    assert!(payment_date.is_some());
    assert_eq!(payment_method.as_deref(), Some("bank_transfer"));
}

/// QA 2026-10-31: paying an invoice says nothing about the other documents of
/// the order, and taking the money back gives the document its status back.
#[tokio::test]
async fn paid_invoice_marks_only_its_own_documents_and_a_reversal_undoes_the_mark() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-doc-scope");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let named = Uuid::new_v4();
    let unrelated = Uuid::new_v4();
    for (document_id, name) in [(named, "named.pdf"), (unrelated, "unrelated.pdf")] {
        seed_supporting_document(
            &pool,
            document_id,
            patient_id,
            order_id,
            admin_id,
            name,
            name,
        )
        .await;
    }
    sqlx::query("UPDATE documents SET financial_status = 'billed_to_patient' WHERE id = $1")
        .bind(named)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE documents SET financial_status = 'open' WHERE id = $1")
        .bind(unrelated)
        .execute(&pool)
        .await
        .unwrap();
    let leistung_id = seed_order_leistung_finance(
        &pool,
        order_id,
        "Clinic passthrough with receipt",
        80.0,
        0.0,
        true,
        "approved",
    )
    .await;
    sqlx::query("UPDATE order_leistungen SET external_document_id = $2 WHERE id = $1")
        .bind(leistung_id)
        .bind(named)
        .execute(&pool)
        .await
        .unwrap();

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote["id"].as_str().unwrap(),
        "final",
        "2026-05-31",
    )
    .await;
    let invoice_id = invoice["id"].as_str().unwrap();

    let (status, payment) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/payments"),
        &billing_bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": invoice["total_gross"],
            "payment_method": "bank_transfer",
            "received_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{payment}");
    assert_eq!(payment["invoice"]["status"], "paid", "{payment}");
    let document_state = |document_id: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_as::<_, (Option<String>, Option<chrono::NaiveDate>, Option<String>)>(
                "SELECT financial_status, payment_date, payment_method FROM documents WHERE id = $1",
            )
            .bind(document_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let (status_after, paid_on, method) = document_state(named).await;
    assert_eq!(status_after.as_deref(), Some("reimbursed"));
    assert!(paid_on.is_some());
    assert_eq!(method.as_deref(), Some("bank_transfer"));
    assert_eq!(
        document_state(unrelated).await,
        (Some("open".to_string()), None, None)
    );

    let payment_id = payment["payment_transaction_id"].as_str().unwrap();
    let (status, reversal) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/payments/{payment_id}/reversal"),
        &billing_bearer,
        Some(json!({ "note": "Receipt belonged to another invoice" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reversal}");
    assert_eq!(
        document_state(named).await,
        (Some("billed_to_patient".to_string()), None, None)
    );
    let undone: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM audit_log
           WHERE action = 'undo_reimbursed_financial_documents' AND entity_id = $1::uuid"#,
    )
    .bind(invoice_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(undone, 1);
}

#[tokio::test]
async fn second_advance_invoice_for_same_quote_is_rejected() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-advance-duplicate");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(
        &pool,
        order_id,
        "Advance duplicate guard",
        350.0,
        "approved",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "advance" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["invoice_type"], "advance");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "advance" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["message"]
            .as_str()
            .unwrap()
            .contains("active invoice already exists")
    );
}

#[tokio::test]
// Invoices are issued without a separate accounting release: the order gate
// only steers other order operations.
async fn invoice_creation_does_not_wait_for_billing_release() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-billing-gate");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id =
        seed_order_with_process_gates(&pool, patient_id, admin_id, &tag, "pending", "not_covered")
            .await;
    set_order_process_gates(&pool, order_id, billing_id, "pending", "not_covered").await;
    seed_order_leistung(&pool, order_id, "Approved gated block", 180.0, "approved").await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["invoice_type"], "final");
}

#[tokio::test]
async fn billing_can_update_invoice_payment_state_and_interpreter_cannot_access_invoice() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-payment");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let interpreter_id = seed_user(&pool, &tag, "interpreter").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(
        &pool,
        order_id,
        "Approved interpreter billing line",
        120.0,
        "approved",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let interpreter_bearer = auth_header_for(interpreter_id, "interpreter");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let invoice_id = body["id"].as_str().unwrap();
    let total_gross: f64 = body["total_gross"].as_str().unwrap().parse().unwrap();

    let (unreleased_status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "paid", "paid_amount": total_gross })),
    )
    .await;
    assert_eq!(unreleased_status, StatusCode::CONFLICT);
    release_invoice(&app, &billing_bearer, invoice_id).await;

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({
            "status": "sent",
            "paid_amount": total_gross
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "paid");
    assert_eq!(body["paid_amount"], total_gross.to_string());
    assert!(body["paid_at"].as_str().is_some());

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &interpreter_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let row = sqlx::query("SELECT paid_amount, status FROM invoices WHERE id = $1")
        .bind(Uuid::parse_str(invoice_id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    let status_value: String = row.try_get("status").unwrap();
    assert_eq!(status_value, "paid");
}

#[tokio::test]
async fn paid_invoice_and_external_invoice_materialize_accounting_ledger_without_duplicates() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("accounting-ledger");
    let ledger_year = current_ledger_year();
    let invoice_due_date = format!("{ledger_year}-05-20");
    let external_invoice_number = format!("EXT-{tag}");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let provider_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, fachbereich, address_country)
           VALUES ($1, 'medical', 'Berlin', 'Cardiology', 'DE')
           RETURNING id"#,
    )
    .bind(format!("Clinic {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung_finance(
        &pool,
        order_id,
        "Medical service",
        100.0,
        19.0,
        false,
        "approved",
    )
    .await;
    let clinic_passthrough = seed_order_leistung_finance(
        &pool,
        order_id,
        "Clinic passthrough",
        50.0,
        0.0,
        true,
        "approved",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    let (status, invoice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let invoice_id = invoice["id"].as_str().unwrap();
    let total_gross: f64 = invoice["total_gross"].as_str().unwrap().parse().unwrap();

    let released = release_invoice(&app, &billing_bearer, invoice_id).await;
    let invoice_number = released["invoice_number"].as_str().unwrap().to_string();
    let invoice_number = invoice_number.as_str();
    sqlx::query("UPDATE invoices SET due_date = $2::date WHERE id = $1::uuid")
        .bind(invoice_id)
        .bind(&invoice_due_date)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({
            "status": "paid",
            "paid_amount": total_gross
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "invoice update body: {:?}", body);

    // The clinic bill pays the pass-through line (mandatory since 2026-11-30).
    let (status, external_invoice_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/external-invoices"),
        &billing_bearer,
        Some(json!({
            "provider_id": provider_id,
            "order_leistung_id": clinic_passthrough,
            "external_invoice_number": external_invoice_number.clone(),
            "invoice_date": "2026-04-10",
            "due_date": "2026-04-25",
            "amount_net": 50.0,
            "amount_vat": 10.0,
            "amount_gross": 60.0,
            "currency": "EUR",
            "status": "received",
            "notes": "Clinic bill"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let external_invoice_id = external_invoice_body["id"].as_str().unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/external-invoices/{external_invoice_id}/update"),
        &billing_bearer,
        Some(json!({ "status": "approved" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let provider_payment_account_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM company_financial_accounts WHERE currency = 'EUR' AND is_default",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/company-provider-liabilities/{external_invoice_id}/settlements"),
        &billing_bearer,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "financial_account_id": provider_payment_account_id,
            "amount_gross": "60.00",
            "paid_on": gmed_server::app_time::today().to_string(),
            "payment_method": "bank_transfer",
            "reference": "Clinic bill settlement"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, ledger) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/accounting-ledger?year={ledger_year}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entries = ledger["entries"].as_array().unwrap();
    let scoped_entries = accounting_entries_for_invoice_or_external(
        entries,
        invoice_number,
        &external_invoice_number,
    );
    assert_eq!(scoped_entries.len(), 3);
    let categories = scoped_entries
        .iter()
        .map(|entry| entry["category"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert!(categories.contains(&"service_revenue".to_string()));
    assert!(categories.contains(&"cost_passthrough_revenue".to_string()));
    assert!(categories.contains(&"provider_expense".to_string()));

    let invoice_entries = accounting_entries_for_invoice(entries, invoice_number);
    assert_eq!(invoice_entries.len(), 2);
    let invoice_income_gross = invoice_entries
        .iter()
        .map(|entry| accounting_amount_gross(entry))
        .sum::<f64>();
    assert_money_close(invoice_income_gross, total_gross);
    let cost_passthrough_entry = scoped_entries
        .iter()
        .find(|entry| entry["category"] == "cost_passthrough_revenue")
        .unwrap();
    assert_money_close(accounting_amount_gross(cost_passthrough_entry), 50.0);
    let provider_expense_entry = scoped_entries
        .iter()
        .find(|entry| entry["category"] == "provider_expense")
        .unwrap();
    assert_money_close(accounting_amount_gross(provider_expense_entry), 60.0);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({
            "status": "paid",
            "paid_amount": total_gross
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/external-invoices/{external_invoice_id}/update"),
        &billing_bearer,
        Some(json!({
            "status": "paid"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, ledger) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/accounting-ledger?year={ledger_year}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entries = ledger["entries"].as_array().unwrap();
    let scoped_entries = accounting_entries_for_invoice_or_external(
        entries,
        invoice_number,
        &external_invoice_number,
    );
    assert_eq!(scoped_entries.len(), 3);
}

#[tokio::test]
async fn ceo_assistant_can_read_accounting_ledger_export_and_sales_cannot() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("accounting-ledger-rbac");
    let ledger_year = current_ledger_year();
    let invoice_due_date = format!("{ledger_year}-05-22");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let ceo_assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let sales_id = seed_user(&pool, &tag, "sales").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Accounting scope line", 120.0, "approved").await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let assistant_bearer = auth_header_for(ceo_assistant_id, "ceo_assistant");
    let sales_bearer = auth_header_for(sales_id, "sales");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_id,
        "final",
        &invoice_due_date,
    )
    .await;
    let invoice_id = invoice["id"].as_str().unwrap();
    let invoice_number = invoice["invoice_number"].as_str().unwrap();
    let total_gross: f64 = invoice["total_gross"].as_str().unwrap().parse().unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({
            "status": "paid",
            "paid_amount": total_gross
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/accounting-ledger?year={ledger_year}"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entries = body["entries"].as_array().unwrap();
    let invoice_entries = accounting_entries_for_invoice(entries, invoice_number);
    assert_eq!(invoice_entries.len(), 1);

    let (status, headers, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/accounting-ledger/export?year={ledger_year}"),
        &assistant_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("text/csv; charset=utf-8")
    );
    let csv = String::from_utf8(bytes).unwrap();
    // German bookkeeping export: German columns and booking terms, no
    // technical English (QA D3, ledger CSV remark).
    assert!(csv.starts_with("\u{feff}Buchungsdatum;Buchungsart;Zahlungswirksam;"));
    assert!(csv.contains(invoice["invoice_number"].as_str().unwrap()));
    assert!(csv.contains(";Zahlungseingang;ja;Einnahme;"), "{csv}");
    assert!(!csv.contains("invoice_payment"), "{csv}");

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/accounting-ledger?year={ledger_year}"),
        &sales_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, _) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/accounting-ledger/export?year={ledger_year}"),
        &sales_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn billing_can_run_first_and_second_dunning_then_collections() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-dunning");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(
        &pool,
        order_id,
        "Approved financial block",
        210.0,
        "approved",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_id,
        "final",
        "2026-03-01",
    )
    .await;
    let invoice_id = invoice["id"].as_str().unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "sent");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &billing_bearer,
        Some(json!({ "level": "first", "note": "First notice" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["level"], "first");
    assert_eq!(body["automatic"], false);
    assert!(body["created_by_name"].is_string(), "{body}");
    let first_deadline = body["payment_due_date"].as_str().unwrap().to_string();

    // QA D2-06: the next level waits for the deadline of the reminder
    // ("trotz unserer Zahlungserinnerung" is true only then).
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &billing_bearer,
        Some(json!({ "level": "second", "note": "Second notice" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "dunning_previous_deadline_running");
    assert_eq!(body["previous_level"], "first");
    assert_eq!(body["payment_due_date"], first_deadline.as_str());
    assert_eq!(body["override_allowed"], false);
    // Only the CEO may send it earlier, with a reason.
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &billing_bearer,
        Some(json!({ "level": "second", "deadline_override_reason": "Schuldner verweigert" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    sqlx::query(
        "UPDATE invoice_dunning_events SET payment_due_date = CURRENT_DATE - 1
         WHERE invoice_id = $1 AND level = 'first'",
    )
    .bind(Uuid::parse_str(invoice_id).unwrap())
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &billing_bearer,
        Some(json!({ "level": "second", "note": "Second notice" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["level"], "second");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &billing_bearer,
        Some(json!({ "level": "collections", "note": "Collections approved" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["previous_level"], "second");
    let ceo_bearer = auth_header_for(seed_user(&pool, &tag, "ceo").await, "ceo");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &ceo_bearer,
        Some(json!({ "level": "collections", "deadline_override_reason": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &ceo_bearer,
        Some(json!({
            "level": "collections",
            "note": "Collections approved",
            "deadline_override_reason": "Schuldner verweigert die Zahlung schriftlich"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["level"], "collections");
    support::wait_until("dunning override audit", || {
        let pool = pool.clone();
        let invoice_id = invoice_id.to_string();
        async move {
            sqlx::query_scalar::<_, i64>(
                r#"SELECT count(*) FROM audit_log
                   WHERE entity_id = $1::uuid AND action = 'create_invoice_dunning_event'
                     AND context -> 'deadline_override' ->> 'reason'
                         = 'Schuldner verweigert die Zahlung schriftlich'"#,
            )
            .bind(invoice_id)
            .fetch_one(&pool)
            .await
            .unwrap()
                == 1
        }
    })
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 3);

    let invoice_status: String = sqlx::query_scalar("SELECT status FROM invoices WHERE id = $1")
        .bind(Uuid::parse_str(invoice_id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(invoice_status, "overdue");
}

#[tokio::test]
async fn dunning_sequence_requires_previous_step_and_billing_role() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-dunning-sequence");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Approved dunning block", 150.0, "approved").await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_id,
        "final",
        "2026-03-01",
    )
    .await;
    let invoice_id = invoice["id"].as_str().unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &billing_bearer,
        Some(json!({ "level": "second" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap()
            .contains("requires a first reminder")
    );

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &pm_bearer,
        Some(json!({ "level": "first" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn dunning_is_blocked_for_paid_invoice() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-dunning-paid");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Approved paid block", 95.0, "approved").await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_id,
        "final",
        "2026-03-01",
    )
    .await;
    let invoice_id = invoice["id"].as_str().unwrap();
    let total_gross = invoice["total_gross"]
        .as_str()
        .unwrap()
        .parse::<f64>()
        .unwrap();

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "sent", "paid_amount": total_gross })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &billing_bearer,
        Some(json!({ "level": "first" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["message"]
            .as_str()
            .unwrap()
            .contains("not eligible for dunning")
    );
}

#[tokio::test]
async fn auto_dunning_scheduler_marks_overdue_and_advances_reminder_levels() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-auto-dunning");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let order_first = seed_order(&pool, patient_id, admin_id, &format!("{tag}-first")).await;
    seed_order_leistung(&pool, order_first, "Auto first block", 110.0, "approved").await;
    let quote_first = create_quote(&app, &pm_bearer, order_first).await;
    let invoice_first = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_first["id"].as_str().unwrap(),
        "final",
        "2026-03-01",
    )
    .await;
    let invoice_first_id = Uuid::parse_str(invoice_first["id"].as_str().unwrap()).unwrap();
    sqlx::query("UPDATE invoices SET status = 'sent' WHERE id = $1")
        .bind(invoice_first_id)
        .execute(&pool)
        .await
        .unwrap();

    let order_second = seed_order(&pool, patient_id, admin_id, &format!("{tag}-second")).await;
    seed_order_leistung(&pool, order_second, "Auto second block", 120.0, "approved").await;
    let quote_second = create_quote(&app, &pm_bearer, order_second).await;
    let invoice_second = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_second["id"].as_str().unwrap(),
        "final",
        "2026-02-20",
    )
    .await;
    let invoice_second_id = Uuid::parse_str(invoice_second["id"].as_str().unwrap()).unwrap();
    sqlx::query("UPDATE invoices SET status = 'overdue' WHERE id = $1")
        .bind(invoice_second_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO invoice_dunning_events (
                invoice_id, level, note, due_date_snapshot, balance_due, created_by, sent_at, created_at
           ) VALUES ($1, 'first', 'Seeded first reminder', $2, $3, $4, now() - interval '15 days', now() - interval '15 days')"#,
    )
    .bind(invoice_second_id)
    .bind(Some(chrono::NaiveDate::from_ymd_opt(2026, 2, 20).unwrap()))
    .bind(
        rust_decimal::Decimal::from_str_exact(invoice_second["total_gross"].as_str().unwrap())
            .unwrap(),
    )
    .bind(billing_id)
    .execute(&pool)
    .await
    .unwrap();

    let order_collections =
        seed_order(&pool, patient_id, admin_id, &format!("{tag}-collections")).await;
    seed_order_leistung(
        &pool,
        order_collections,
        "Auto collections block",
        130.0,
        "approved",
    )
    .await;
    let quote_collections = create_quote(&app, &pm_bearer, order_collections).await;
    let invoice_collections = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_collections["id"].as_str().unwrap(),
        "final",
        "2026-02-10",
    )
    .await;
    let invoice_collections_id =
        Uuid::parse_str(invoice_collections["id"].as_str().unwrap()).unwrap();
    sqlx::query("UPDATE invoices SET status = 'overdue' WHERE id = $1")
        .bind(invoice_collections_id)
        .execute(&pool)
        .await
        .unwrap();
    let collections_balance =
        rust_decimal::Decimal::from_str_exact(invoice_collections["total_gross"].as_str().unwrap())
            .unwrap();
    sqlx::query(
        r#"INSERT INTO invoice_dunning_events (
                invoice_id, level, note, due_date_snapshot, balance_due, created_by, sent_at, created_at
           ) VALUES
                ($1, 'first', 'Seeded first reminder', $2, $3, $4, now() - interval '45 days', now() - interval '45 days'),
                ($1, 'second', 'Seeded second reminder', $2, $3, $4, now() - interval '29 days', now() - interval '29 days')"#,
    )
    .bind(invoice_collections_id)
    .bind(Some(chrono::NaiveDate::from_ymd_opt(2026, 2, 10).unwrap()))
    .bind(collections_balance)
    .bind(billing_id)
    .execute(&pool)
    .await
    .unwrap();

    let state = AppState::new(
        pool.clone(),
        TEST_SECRET,
        SettingsCache::new(TokenSettings::default()),
    )
    .with_audit_sender(audit::spawn_writer(
        pool.clone(),
        "test-audit-ip-salt".to_string(),
    ));
    let summary = gmed_server::routes::invoices::run_auto_dunning_scheduler_once(&state)
        .await
        .unwrap();

    assert_eq!(summary.overdue_marked, 1);
    assert_eq!(summary.dunning_events_created, 3);

    let invoice_first_status: String =
        sqlx::query_scalar("SELECT status FROM invoices WHERE id = $1")
            .bind(invoice_first_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(invoice_first_status, "overdue");

    let first_levels: Vec<String> = sqlx::query_scalar(
        "SELECT level FROM invoice_dunning_events WHERE invoice_id = $1 ORDER BY sent_at, created_at",
    )
    .bind(invoice_first_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(first_levels, vec!["first".to_string()]);

    let second_levels: Vec<String> = sqlx::query_scalar(
        "SELECT level FROM invoice_dunning_events WHERE invoice_id = $1 ORDER BY sent_at, created_at",
    )
    .bind(invoice_second_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        second_levels,
        vec!["first".to_string(), "second".to_string()]
    );

    let collections_levels: Vec<String> = sqlx::query_scalar(
        "SELECT level FROM invoice_dunning_events WHERE invoice_id = $1 ORDER BY sent_at, created_at",
    )
    .bind(invoice_collections_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        collections_levels,
        vec![
            "first".to_string(),
            "second".to_string(),
            "collections".to_string()
        ]
    );

    // QA D2-12: the system sends them, no employee is named and no English
    // note is stored (the UI words the step by level).
    let auto_steps: Vec<(Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT created_by, note FROM invoice_dunning_events
         WHERE invoice_id IN ($1, $2, $3)
           AND automatic",
    )
    .bind(invoice_first_id)
    .bind(invoice_second_id)
    .bind(invoice_collections_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(auto_steps.len(), 3);
    assert!(
        auto_steps
            .iter()
            .all(|(author, note)| author.is_none() && note.is_none()),
        "{auto_steps:?}"
    );
    let (status, events) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_first_id}/dunning"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{events}");
    assert_eq!(events[0]["automatic"], true, "{events}");
    assert!(events[0]["created_by_name"].is_null(), "{events}");
    let (status, events) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_second_id}/dunning"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{events}");
    assert_eq!(
        events[0]["automatic"], false,
        "the seeded manual step keeps its author"
    );
    assert!(events[0]["created_by_name"].is_string(), "{events}");

    support::wait_until("auto dunning audit rows", || async {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint
             FROM audit_log
             WHERE action = 'auto_create_invoice_dunning_event'
               AND entity_type = 'invoice'
               AND entity_id IN ($1, $2, $3)",
        )
        .bind(invoice_first_id)
        .bind(invoice_second_id)
        .bind(invoice_collections_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        count >= 3
    })
    .await;
    let auto_dunning_audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint
         FROM audit_log
         WHERE action = 'auto_create_invoice_dunning_event'
           AND entity_type = 'invoice'
           AND entity_id IN ($1, $2, $3)",
    )
    .bind(invoice_first_id)
    .bind(invoice_second_id)
    .bind(invoice_collections_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(auto_dunning_audit_count, 3);

    // Every automatic step sent its letter, with a new deadline.
    let letters: i64 = sqlx::query_scalar(
        r#"SELECT count(*)::bigint
           FROM invoice_documents letter
           JOIN invoice_dunning_events event ON event.id = letter.dunning_event_id
           WHERE letter.document_kind = 'dunning_letter'
             AND event.automatic
             AND letter.generated_by IS NULL
             AND event.payment_due_date IS NOT NULL
             AND event.invoice_id IN ($1, $2, $3)"#,
    )
    .bind(invoice_first_id)
    .bind(invoice_second_id)
    .bind(invoice_collections_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(letters, 3);
}

/// Each dunning step sends a stored letter (Zahlungserinnerung, 1. and
/// 2. Mahnung) naming the invoice, the open amount and a new deadline; staff
/// download it from the invoice, the patient from the portal. Events recorded
/// before letters existed get theirs on the first download.
#[tokio::test]
async fn dunning_letters_are_stored_and_reach_staff_and_patient() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("dunning-letters");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"UPDATE patients
           SET address_street = 'Hauptstraße 1', address_zip = '80331',
               address_city = 'München', address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();
    seed_agency_invoice_settings(&pool, admin_id).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let patient_bearer = auth_header_for(patient_user_id, "patient");
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Mahnbare Leistung", 100.0, "approved").await;
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote["id"].as_str().unwrap(),
        "final",
        "2026-03-01",
    )
    .await;
    let invoice_id = invoice["id"].as_str().unwrap().to_string();
    let invoice_number = invoice["invoice_number"].as_str().unwrap().to_string();

    let (status, reminder) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &billing_bearer,
        Some(json!({ "level": "first" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reminder}");
    let reminder_id = reminder["id"].as_str().unwrap().to_string();
    let today = gmed_server::app_time::today();
    assert_eq!(
        reminder["payment_due_date"],
        (today + chrono::Duration::days(14)).to_string()
    );
    assert_eq!(
        reminder["letter"]["file_name"],
        format!("ZAHLUNGSERINNERUNG-{invoice_number}.pdf")
    );

    let (status, headers, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/dunning/{reminder_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(document_source(&headers), "stored");
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(text.contains("Zahlungserinnerung"), "{text}");
    assert!(text.contains(&invoice_number), "{text}");
    assert!(text.contains("119,00 €"), "{text}");
    assert!(text.contains("Zahlbar bis"), "{text}");
    assert!(
        text.contains(
            &(today + chrono::Duration::days(14))
                .format("%d.%m.%Y")
                .to_string()
        ),
        "{text}"
    );
    assert!(text.contains("Hauptstraße 1"), "{text}");
    // The database clock steps back before the next letters (seen under CI
    // load, 2026-10-12): the list still follows the levels, not the clock.
    // The reminder's deadline has passed (the 1. Mahnung waits for it, QA
    // D2-06).
    sqlx::query(
        "UPDATE invoice_dunning_events SET sent_at = sent_at + interval '30 seconds', created_at = created_at + interval '30 seconds', payment_due_date = CURRENT_DATE - 1 WHERE id = $1::uuid",
    )
    .bind(&reminder_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, first_notice) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &billing_bearer,
        Some(json!({ "level": "second" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first_notice}");

    // An event recorded before letters existed gets its letter on download.
    let legacy_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoice_dunning_events (
                invoice_id, level, note, due_date_snapshot, balance_due, created_by
           ) VALUES ($1::uuid, 'collections', 'Legacy step', '2026-03-01', 119, $2)
           RETURNING id"#,
    )
    .bind(&invoice_id)
    .bind(billing_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, headers, first_bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/dunning/{legacy_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(document_source(&headers), "stored-on-first-download");
    let text = pdf_extract::extract_text_from_mem(&first_bytes).unwrap();
    assert!(text.contains("2. Mahnung"), "{text}");
    assert!(text.contains("Inkassounternehmen"), "{text}");
    let (_, headers, second_bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/dunning/{legacy_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(document_source(&headers), "stored");
    assert_eq!(first_bytes, second_bytes);

    let (status, events) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let events = events.as_array().unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(
        events
            .iter()
            .map(|event| event["level"].as_str().unwrap_or_default())
            .collect::<Vec<_>>(),
        ["first", "second", "collections"]
    );
    assert!(
        events
            .iter()
            .all(|event| event["letter"]["file_name"].is_string())
    );

    // The patient sees the letters in the portal.
    let (status, letters) = json_request(
        &app,
        "GET",
        &format!("/api/v1/me/invoices/{invoice_id}/dunning"),
        &patient_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{letters}");
    let titles = letters["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["title"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        titles,
        vec!["Zahlungserinnerung", "1. Mahnung", "2. Mahnung"]
    );
    let (status, _, portal_bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/me/invoices/{invoice_id}/dunning/{reminder_id}/pdf"),
        &patient_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(portal_bytes, bytes);

    // Hidden amounts hide the letters too.
    sqlx::query("UPDATE invoices SET hide_amounts_from_patient = true WHERE id = $1::uuid")
        .bind(&invoice_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/me/invoices/{invoice_id}/dunning"),
        &patient_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn staff_can_download_invoice_pdf_document() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-pdf-staff");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Approved PDF line", 145.0, "approved").await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_id,
        "final",
        "2026-05-30",
    )
    .await;
    let invoice_id = invoice["id"].as_str().unwrap();
    let invoice_number = invoice["invoice_number"].as_str().unwrap();

    let (status, headers, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("application/pdf")
    );
    let disposition = headers
        .get("content-disposition")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert!(disposition.contains("RECHNUNG-"));
    assert!(disposition.contains(invoice_number));
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.len() > 1_000);
    let pdf_text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(pdf_text.contains(invoice_number));
    assert!(pdf_text.contains("Approved PDF line"));
}

/// The e-invoice of a released invoice, exported as sample `name` when
/// `EINVOICE_SAMPLE_DIR` is set.
async fn einvoice_xml(app: &axum::Router, bearer: &str, invoice_id: &str, name: &str) -> String {
    let (status, _, xml) = binary_request(
        app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/zugferd.xml"),
        bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&xml));
    let xml = String::from_utf8(xml).unwrap();
    support::export_einvoice_sample(&format!("{name}.xml"), xml.as_bytes());
    xml
}

async fn seed_agency_invoice_settings(pool: &PgPool, admin_id: Uuid) {
    for (key, value) in [
        ("agency_name", "GMED Test Agentur"),
        (
            "agency_address",
            "Albert-Schweitzer-Straße 56\n81735 München",
        ),
        ("agency_country_code", "DE"),
        ("agency_tax_number", "143/999/00001"),
    ] {
        sqlx::query(
            r#"INSERT INTO system_settings (key, value, description, updated_by)
               VALUES ($1, to_jsonb($2::text), $1, $3)
               ON CONFLICT (key)
               DO UPDATE SET value = EXCLUDED.value, updated_by = EXCLUDED.updated_by"#,
        )
        .bind(key)
        .bind(value)
        .bind(admin_id)
        .execute(pool)
        .await
        .unwrap();
    }
}

/// The payer is the invoice recipient on the printed invoice and the
/// e-invoice buyer alike, with the payer's own address, never the patient's.
#[tokio::test]
async fn invoice_recipient_is_the_payer_in_pdf_and_einvoice() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-recipient");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"UPDATE patients
           SET address_street = 'Patientenweg 9', address_zip = '80331',
               address_city = 'München', address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();
    seed_agency_invoice_settings(&pool, admin_id).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    let service_id =
        seed_order_leistung(&pool, order_id, "Dolmetscherstunde", 100.0, "approved").await;
    sqlx::query("UPDATE order_leistungen SET delivered_at = '2026-09-03T10:00:00Z' WHERE id = $1")
        .bind(service_id)
        .execute(&pool)
        .await
        .unwrap();
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    let (status, draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    assert_eq!(
        draft["recipient"]["name"],
        format!("First {tag} Last {tag}")
    );
    assert_eq!(draft["recipient"]["street"], "Patientenweg 9");
    assert_eq!(draft["recipient"]["is_payer"], false);

    let relation_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patient_relations (patient_id, related_name, relation_type)
           VALUES ($1, 'Ivan Zahler', 'parent') RETURNING id"#,
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, updated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/payer"),
        &billing_bearer,
        Some(json!({
            "payer_patient_relation_id": relation_id,
            "payer_contact_name": null,
            // The brother pays for the adult patient: a deliberate
            // Kostenübernehmer, so the release asks nothing.
            "payer_role": "cost_bearer",
            "payer_address_street": "Kyivska 5",
            "payer_address_zip": "01001",
            "payer_address_city": "Kyiv",
            "payer_address_country": "Ukraine",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["payer"]["address_city"], "Kyiv");
    assert_eq!(updated["recipient"]["name"], "Ivan Zahler");
    assert_eq!(updated["recipient"]["street"], "Kyivska 5");
    assert_eq!(updated["recipient"]["is_payer"], true);
    assert_eq!(updated["recipient"]["has_postal_address"], true);
    assert_eq!(
        updated["payer_relation_options"][0]["id"],
        relation_id.to_string()
    );

    identify_invoice_payer(&pool, &invoice_id).await;
    release_invoice(&app, &billing_bearer, &invoice_id).await;

    let xml = einvoice_xml(&app, &billing_bearer, &invoice_id, "payer-final").await;
    let buyer = xml
        .split("<ram:BuyerTradeParty>")
        .nth(1)
        .and_then(|rest| rest.split("</ram:BuyerTradeParty>").next())
        .unwrap();
    assert!(
        buyer.contains("<ram:Name>Ivan Zahler</ram:Name>"),
        "{buyer}"
    );
    assert!(
        buyer.contains("<ram:LineOne>Kyivska 5</ram:LineOne>"),
        "{buyer}"
    );
    assert!(
        buyer.contains("<ram:CountryID>UA</ram:CountryID>"),
        "{buyer}"
    );
    assert!(!buyer.contains("Patientenweg"), "{buyer}");

    let (status, _, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(text.contains("Ivan Zahler"), "{text}");
    assert!(text.contains("Kyivska 5"), "{text}");
    assert!(text.contains("01001 Kyiv"), "{text}");
    assert!(!text.contains("Patientenweg 9"), "{text}");
    assert!(
        !text.contains("01.01.1990"),
        "birth date must not be printed"
    );
    assert!(text.contains("Leistungsdatum"), "{text}");
    assert!(text.contains("03.09.2026"), "{text}");
}

/// Owner decision 2026-11-28: «Отметить как оказанную» states the day the
/// service was rendered. The position of the invoice carries that day and the
/// «Leistungszeitraum» counts it, also in an order with planned visits (where
/// the day of the click alone would give no date). A day still ahead is
/// refused; without a day the service is rendered today.
#[tokio::test]
async fn a_service_marked_delivered_by_hand_states_its_day() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("service-date");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"UPDATE patients
           SET address_street = 'Hauptstraße 1', address_zip = '80331',
               address_city = 'München', address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();
    seed_agency_invoice_settings(&pool, admin_id).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let today = gmed_server::app_time::today();
    let rendered_on = today - chrono::Duration::days(3);

    // The order has a visit, so it has a planned period of its own.
    let order = seed_order(&pool, patient_id, admin_id, &tag).await;
    sqlx::query(
        r#"INSERT INTO appointments (
               patient_id, order_id, appointment_type, title, date, status, created_by
           ) VALUES ($1, $2, 'non_medical', 'Termin', $3, 'planned', $4)"#,
    )
    .bind(patient_id)
    .bind(order)
    .bind(today - chrono::Duration::days(10))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let consulting = seed_order_leistung(&pool, order, "Beratungsleistung", 108.0, "planned").await;
    let transfer = seed_order_leistung(&pool, order, "Transferorganisation", 50.0, "planned").await;
    let deliver = |service: Uuid, body: Option<Value>| {
        let app = app.clone();
        let bearer = pm_bearer.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/orders/{order}/leistungen/{service}/deliver"),
                &bearer,
                body,
            )
            .await
        }
    };

    let (status, refused) = deliver(
        consulting,
        Some(json!({ "service_date": (today + chrono::Duration::days(1)).to_string() })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    let (status, delivered) = deliver(
        consulting,
        Some(json!({ "service_date": rendered_on.to_string() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{delivered}");
    // No day given: rendered today.
    let (status, delivered) = deliver(transfer, None).await;
    assert_eq!(status, StatusCode::OK, "{delivered}");
    let stored: Vec<(Uuid, Option<chrono::NaiveDate>)> = sqlx::query_as(
        "SELECT id, service_date FROM order_leistungen WHERE order_id = $1 ORDER BY created_at, id",
    )
    .bind(order)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        stored,
        vec![(consulting, Some(rendered_on)), (transfer, Some(today))]
    );

    // The day can be corrected while no issued invoice bills the service:
    // typed a day too late, set right afterwards. Never a day ahead.
    let correct = |service: Uuid, day: chrono::NaiveDate| {
        let app = app.clone();
        let bearer = pm_bearer.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/orders/{order}/leistungen/{service}/service-date"),
                &bearer,
                Some(json!({ "service_date": day.to_string() })),
            )
            .await
        }
    };
    let (status, refused) = correct(consulting, today + chrono::Duration::days(1)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    let (status, corrected) = correct(consulting, today - chrono::Duration::days(2)).await;
    assert_eq!(status, StatusCode::OK, "{corrected}");
    let (status, corrected) = correct(consulting, rendered_on).await;
    assert_eq!(status, StatusCode::OK, "{corrected}");

    let quote = create_quote(&app, &pm_bearer, order).await;
    let (status, draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{}/invoices", quote["id"].as_str().unwrap()),
        &billing_bearer,
        Some(json!({
            "invoice_type": "interim",
            "line_items": [
                { "line_index": 0, "quantity": 1 },
                { "line_index": 1, "quantity": 1 },
            ],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let mut days = detail["line_items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|line| line["service_date"].as_str().map(str::to_string))
        .collect::<Vec<_>>();
    days.sort();
    assert_eq!(
        days,
        vec![rendered_on.to_string(), today.to_string()],
        "{detail}"
    );

    let (status, _, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(text.contains("DATUM"), "{text}");
    // Once in the period of the header, once in its row.
    for day in [rendered_on, today] {
        let printed = day.format("%d.%m.%Y").to_string();
        assert!(text.matches(&printed).count() >= 2, "{printed}: {text}");
    }
    // The planned visit of ten days ago is no service day of this invoice.
    assert!(
        !text.contains(
            &(today - chrono::Duration::days(10))
                .format("%d.%m.%Y")
                .to_string()
        ),
        "{text}"
    );

    // The e-invoice states the same day per position (BG-26) beside the
    // period of the invoice: two lines, one invoice.
    release_invoice(&app, &billing_bearer, &invoice_id).await;
    let xml = einvoice_xml(&app, &billing_bearer, &invoice_id, "service-date").await;
    assert_eq!(
        xml.matches("<ram:BillingSpecifiedPeriod>").count(),
        3,
        "{xml}"
    );
    assert!(
        xml.contains(&rendered_on.format("%Y%m%d").to_string()),
        "{xml}"
    );
    // An issued invoice keeps the day it was printed with.
    let (status, refused) = correct(consulting, today).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
}

/// Owner request 2026-11-28: every position carries the day it was rendered
/// («Datum» leads the positions table), so hours of two days are two dated
/// rows; a position still planned has no day, and an invoice without any
/// dated position keeps the table without the column.
#[tokio::test]
async fn invoice_positions_carry_the_day_they_were_rendered() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-line-days");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"UPDATE patients
           SET address_street = 'Hauptstraße 1', address_zip = '80331',
               address_city = 'München', address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();
    seed_agency_invoice_settings(&pool, admin_id).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    // Two hours on 27.11., three on 28.11., one service still planned.
    let order = seed_order(&pool, patient_id, admin_id, &format!("{tag}-a")).await;
    for (description, quantity, delivered_at) in [
        ("Dolmetscherstunde Tag eins", 2_i32, "2026-11-27T09:00:00Z"),
        ("Dolmetscherstunde Tag zwei", 3, "2026-11-28T09:00:00Z"),
    ] {
        let service = seed_order_leistung(&pool, order, description, 60.0, "approved").await;
        sqlx::query(
            "UPDATE order_leistungen SET quantity = $2::int, delivered_at = $3::timestamptz WHERE id = $1",
        )
        .bind(service)
        .bind(quantity)
        .bind(delivered_at)
        .execute(&pool)
        .await
        .unwrap();
    }
    seed_order_leistung(&pool, order, "Geplante Leistung", 50.0, "planned").await;
    let quote = create_quote(&app, &pm_bearer, order).await;
    let quote_id = quote["id"].as_str().unwrap().to_string();

    // The create dialog reads the day beside each quote line.
    let (status, offered) = json_request(
        &app,
        "GET",
        &format!("/api/v1/quotes/{quote_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{offered}");
    let offered_days = offered["line_items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["service_date"].as_str().map(str::to_string))
        .collect::<Vec<_>>();
    assert_eq!(
        offered_days,
        vec![
            Some("2026-11-27".to_string()),
            Some("2026-11-28".to_string()),
            None
        ],
        "{offered}"
    );

    let (status, draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({
            "invoice_type": "interim",
            "line_items": [
                { "line_index": 0, "quantity": 2 },
                { "line_index": 1, "quantity": 3 },
                { "line_index": 2, "quantity": 1 },
            ],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let lines = detail["line_items"].as_array().unwrap();
    assert_eq!(lines[0]["service_date"], "2026-11-27", "{detail}");
    assert_eq!(lines[1]["service_date"], "2026-11-28", "{detail}");
    assert!(lines[2].get("service_date").is_none(), "{detail}");

    release_invoice(&app, &billing_bearer, &invoice_id).await;
    let (status, _, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(text.contains("DATUM"), "{text}");
    assert!(text.contains("27.11.2026"), "{text}");
    assert!(text.contains("28.11.2026"), "{text}");
    // The stored positions are untouched: the day is read, not saved.
    let stored: Value = sqlx::query_scalar("SELECT line_items FROM invoices WHERE id = $1::uuid")
        .bind(&invoice_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        stored
            .as_array()
            .unwrap()
            .iter()
            .all(|line| line.get("service_date").is_none()),
        "{stored}"
    );

    // Nothing rendered: no «Datum» column.
    let planned_order = seed_order(&pool, patient_id, admin_id, &format!("{tag}-b")).await;
    seed_order_leistung(&pool, planned_order, "Geplante Leistung", 100.0, "planned").await;
    let quote = create_quote(&app, &pm_bearer, planned_order).await;
    let (status, draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{}/invoices", quote["id"].as_str().unwrap()),
        &billing_bearer,
        Some(json!({
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": 1 }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let planned_invoice = draft["id"].as_str().unwrap().to_string();
    release_invoice(&app, &billing_bearer, &planned_invoice).await;
    let (status, _, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{planned_invoice}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(!text.contains("DATUM"), "{text}");
}

/// QA 2026-11-10, D-01: the release check announced "Leistung noch nicht
/// erbracht" and the issued invoice printed a service date taken from the
/// order's planned appointments. One condition for the warning, the printed
/// invoice and the e-invoice: an interim invoice that bills a service neither
/// delivered nor approved says so; without a rendered service it claims no
/// date, with one it keeps that service's date. A final invoice settles the
/// order and states the service period instead (owner 2026-11-28).
#[tokio::test]
async fn an_invoice_for_services_not_rendered_says_so_as_its_release_check_does() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-not-rendered");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"UPDATE patients
           SET address_street = 'Hauptstraße 1', address_zip = '80331',
               address_city = 'München', address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();
    seed_agency_invoice_settings(&pool, admin_id).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let warning_scope = |detail: &Value| {
        detail["release_checks"]["warnings"]
            .as_array()
            .and_then(|warnings| {
                warnings
                    .iter()
                    .find(|warning| warning["code"] == "services_not_delivered")
            })
            .map(|warning| warning["scope"].as_str().unwrap_or_default().to_string())
    };

    // Every service still planned, and an appointment of the order ahead:
    // the old code dated the invoice by that appointment.
    let planned_order = seed_order(&pool, patient_id, admin_id, &format!("{tag}-a")).await;
    seed_order_leistung(&pool, planned_order, "Geplante Leistung", 100.0, "planned").await;
    sqlx::query(
        r#"INSERT INTO appointments (
               patient_id, order_id, appointment_type, title, date, status, created_by
           ) VALUES ($1, $2, 'non_medical', 'Geplanter Termin', '2027-03-15', 'planned', $3)"#,
    )
    .bind(patient_id)
    .bind(planned_order)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let quote = create_quote(&app, &pm_bearer, planned_order).await;
    let (status, draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{}/invoices", quote["id"].as_str().unwrap()),
        &billing_bearer,
        // Billed ahead of the service.
        Some(json!({
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": 1 }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let planned_invoice = draft["id"].as_str().unwrap().to_string();
    assert_eq!(warning_scope(&draft).as_deref(), Some("all"), "{draft}");
    release_invoice(&app, &billing_bearer, &planned_invoice).await;
    let (status, _, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{planned_invoice}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(text.contains("Leistung noch nicht erbracht"), "{text}");
    // The planned appointment is no service date; it is printed as the
    // expected one (owner 2026-11-17).
    assert!(text.contains("Voraussichtliches Leistungsdatum"), "{text}");
    assert!(text.contains("15.03.2027"), "{text}");
    assert!(!text.contains("Leistungszeitraum"), "{text}");
    let xml = einvoice_xml(
        &app,
        &billing_bearer,
        &planned_invoice,
        "interim-not-rendered",
    )
    .await;
    assert!(
        xml.contains("Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)"),
        "{xml}"
    );
    assert!(!xml.contains("20270315"), "{xml}");
    assert!(!xml.contains("BillingSpecifiedPeriod"), "{xml}");

    // One service delivered, one planned: the delivered day stays and the
    // statement is added.
    let mixed_order = seed_order(&pool, patient_id, admin_id, &format!("{tag}-b")).await;
    let delivered =
        seed_order_leistung(&pool, mixed_order, "Dolmetscherstunde", 100.0, "approved").await;
    sqlx::query("UPDATE order_leistungen SET delivered_at = '2026-09-03T10:00:00Z' WHERE id = $1")
        .bind(delivered)
        .execute(&pool)
        .await
        .unwrap();
    seed_order_leistung(&pool, mixed_order, "Geplante Leistung", 50.0, "planned").await;
    let quote = create_quote(&app, &pm_bearer, mixed_order).await;
    let (status, draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{}/invoices", quote["id"].as_str().unwrap()),
        &billing_bearer,
        Some(json!({
            "invoice_type": "interim",
            "line_items": [
                { "line_index": 0, "quantity": 1 },
                { "line_index": 1, "quantity": 1 },
            ],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let mixed_invoice = draft["id"].as_str().unwrap().to_string();
    assert_eq!(warning_scope(&draft).as_deref(), Some("some"), "{draft}");
    release_invoice(&app, &billing_bearer, &mixed_invoice).await;
    let (status, _, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{mixed_invoice}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(text.contains("Leistungsdatum"), "{text}");
    assert!(text.contains("03.09.2026"), "{text}");
    assert!(text.contains("Übrige Leistungen"), "{text}");
    assert!(text.contains("Leistung noch nicht erbracht"), "{text}");

    // A final invoice for a service still planned: no warning, no «noch
    // nicht erbracht», the appointment of the order is its service date.
    let final_order = seed_order(&pool, patient_id, admin_id, &format!("{tag}-c")).await;
    seed_order_leistung(&pool, final_order, "Geplante Leistung", 100.0, "planned").await;
    sqlx::query(
        r#"INSERT INTO appointments (
               patient_id, order_id, appointment_type, title, date, status, created_by
           ) VALUES ($1, $2, 'non_medical', 'Geplanter Termin', '2027-03-16', 'planned', $3)"#,
    )
    .bind(patient_id)
    .bind(final_order)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let quote = create_quote(&app, &pm_bearer, final_order).await;
    let (status, draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{}/invoices", quote["id"].as_str().unwrap()),
        &billing_bearer,
        // The planned service proposes nothing (S1-2): staff type the quantity.
        Some(json!({
            "invoice_type": "final",
            "line_items": [{ "line_index": 0, "quantity": 1 }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let final_invoice = draft["id"].as_str().unwrap().to_string();
    assert_eq!(warning_scope(&draft), None, "{draft}");
    release_invoice(&app, &billing_bearer, &final_invoice).await;
    let (status, _, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{final_invoice}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(!text.contains("noch nicht erbracht"), "{text}");
    assert!(!text.contains("Voraussichtlich"), "{text}");
    assert!(text.contains("Leistungsdatum"), "{text}");
    assert!(text.contains("16.03.2027"), "{text}");
    let xml = einvoice_xml(&app, &billing_bearer, &final_invoice, "final-planned").await;
    assert!(!xml.contains("noch nicht erbracht"), "{xml}");
}

/// Owner 2026-11-10: the patient is told when an invoice is issued and when
/// a payment is recorded on it — in the portal, linked to the invoice, with
/// the amount unless amounts are hidden; a hidden invoice notifies nobody.
#[tokio::test]
async fn the_patient_is_told_about_an_issued_invoice_and_a_recorded_payment() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-patient-notice");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"UPDATE patients
           SET address_street = 'Hauptstraße 1', address_zip = '80331',
               address_city = 'München', address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();
    seed_agency_invoice_settings(&pool, admin_id).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");

    let notices = |invoice_id: String, kind: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_as::<_, (String, Option<String>)>(
                r#"SELECT title, body FROM user_notifications
                   WHERE user_id = $1 AND kind = $2
                     AND entity_type = 'invoice' AND entity_id = $3::uuid
                   ORDER BY created_at"#,
            )
            .bind(patient_user_id)
            .bind(kind)
            .bind(invoice_id)
            .fetch_all(&pool)
            .await
            .unwrap()
        }
    };

    let mut invoices = Vec::new();
    for suffix in ["shown", "amounts-hidden", "hidden"] {
        let order_id = seed_order(&pool, patient_id, admin_id, &format!("{tag}-{suffix}")).await;
        let service_id =
            seed_order_leistung(&pool, order_id, "Dolmetscherstunde", 100.0, "approved").await;
        sqlx::query(
            "UPDATE order_leistungen SET delivered_at = '2026-09-03T10:00:00Z' WHERE id = $1",
        )
        .bind(service_id)
        .execute(&pool)
        .await
        .unwrap();
        let quote = create_quote(&app, &pm_bearer, order_id).await;
        let (status, draft) = json_request(
            &app,
            "POST",
            &format!("/api/v1/quotes/{}/invoices", quote["id"].as_str().unwrap()),
            &billing_bearer,
            Some(json!({ "invoice_type": "final" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{draft}");
        invoices.push(draft["id"].as_str().unwrap().to_string());
    }
    let (shown, amounts_hidden, hidden) = (
        invoices[0].clone(),
        invoices[1].clone(),
        invoices[2].clone(),
    );
    sqlx::query("UPDATE invoices SET hide_amounts_from_patient = true WHERE id = $1::uuid")
        .bind(&amounts_hidden)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE invoices SET portal_visible = false WHERE id = $1::uuid")
        .bind(&hidden)
        .execute(&pool)
        .await
        .unwrap();

    // A draft tells nobody.
    assert!(notices(shown.clone(), "invoice_issued").await.is_empty());

    for invoice_id in [&shown, &amounts_hidden, &hidden] {
        let released = release_invoice(&app, &billing_bearer, invoice_id).await;
        let (status, payment) = json_request(
            &app,
            "POST",
            &format!("/api/v1/invoices/{invoice_id}/payments"),
            &billing_bearer,
            Some(json!({
                "request_id": Uuid::new_v4(),
                "amount_gross": "40",
                "payment_method": "bank_transfer",
                "payment_reference": "NOTICE",
                "received_on": gmed_server::app_time::today().to_string(),
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{released} {payment}");
    }

    let number: String =
        sqlx::query_scalar("SELECT invoice_number FROM invoices WHERE id = $1::uuid")
            .bind(&shown)
            .fetch_one(&pool)
            .await
            .unwrap();
    let issued = notices(shown.clone(), "invoice_issued").await;
    assert_eq!(issued.len(), 1, "{issued:?}");
    assert!(issued[0].0.contains(&number), "{issued:?}");
    assert!(
        issued[0].1.as_deref().unwrap_or_default().contains('€'),
        "{issued:?}"
    );
    let paid = notices(shown.clone(), "invoice_payment_recorded").await;
    assert_eq!(paid.len(), 1, "{paid:?}");
    let body = paid[0].1.clone().unwrap_or_default();
    assert!(body.contains("40,00") && body.contains(&number), "{body}");

    // Hidden amounts: the notices come without any amount.
    for kind in ["invoice_issued", "invoice_payment_recorded"] {
        let rows = notices(amounts_hidden.clone(), kind).await;
        assert_eq!(rows.len(), 1, "{kind}: {rows:?}");
        let body = rows[0].1.clone().unwrap_or_default();
        assert!(
            !body.contains('€') && !body.contains("40,00"),
            "{kind}: {body}"
        );
    }
    // An invoice hidden from the portal notifies nobody.
    for kind in ["invoice_issued", "invoice_payment_recorded"] {
        assert!(notices(hidden.clone(), kind).await.is_empty(), "{kind}");
    }
}

fn document_source(headers: &axum::http::HeaderMap) -> &str {
    headers
        .get("x-gmed-invoice-document")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

/// GoBD: the issued invoice is rendered once at release and stored; every
/// download serves that copy, whatever changes afterwards. Drafts render as
/// previews and are never stored; invoices released before documents were
/// kept get their copy on the first download.
#[tokio::test]
async fn released_invoice_document_is_stored_once_and_served_unchanged() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-stored-pdf");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"UPDATE patients
           SET address_street = 'Hauptstraße 1', address_zip = '80331',
               address_city = 'München', address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();
    seed_agency_invoice_settings(&pool, admin_id).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let patient_bearer = auth_header_for(patient_user_id, "patient");
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Archivierte Leistung", 100.0, "approved").await;
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();

    let (status, draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    assert!(draft["stored_document"].is_null(), "{draft}");

    // A draft previews live, marked as draft, and is not stored.
    let (status, headers, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(document_source(&headers), "draft-preview");
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(text.contains("ENTWURF"), "{text}");
    let stored_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM invoice_documents WHERE invoice_id = $1::uuid")
            .bind(&invoice_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored_count, 0);

    // Release renders and stores the document.
    let released = release_invoice(&app, &billing_bearer, &invoice_id).await;
    let invoice_number = released["invoice_number"].as_str().unwrap().to_string();
    assert_eq!(released["stored_document"]["generation_trigger"], "release");
    let (stored_sha, stored_trigger): (String, String) = sqlx::query_as(
        "SELECT sha256, generation_trigger FROM invoice_documents
         WHERE invoice_id = $1::uuid AND document_kind = 'invoice'",
    )
    .bind(&invoice_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored_trigger, "release");
    assert_eq!(released["stored_document"]["sha256"], stored_sha);

    // Later changes to the agency or the patient do not reach the issued document.
    sqlx::query(
        "UPDATE system_settings SET value = to_jsonb('Umbenannte Agentur'::text) WHERE key = 'agency_name'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE patients SET address_street = 'Neue Straße 99' WHERE id = $1")
        .bind(patient_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, headers, staff_bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(document_source(&headers), "stored");
    assert_eq!(sha256_hex(&staff_bytes), stored_sha);
    // The archived hybrid (PDF/A-3 + factur-x.xml) for the external check.
    support::export_einvoice_sample("stored-hybrid.pdf", &staff_bytes);
    let text = pdf_extract::extract_text_from_mem(&staff_bytes).unwrap();
    assert!(text.contains(&invoice_number));
    assert!(text.contains("Hauptstraße 1"), "{text}");
    assert!(!text.contains("Neue Straße 99"), "{text}");
    assert!(!text.contains("Umbenannte Agentur"), "{text}");

    let (status, headers, portal_bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/me/invoices/{invoice_id}/pdf"),
        &patient_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(document_source(&headers), "stored");
    assert_eq!(portal_bytes, staff_bytes);

    // The e-invoice XML comes from the archived document too.
    let (status, headers, xml) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/zugferd.xml"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&xml));
    assert_eq!(document_source(&headers), "stored");
    let xml = String::from_utf8(xml).unwrap();
    assert!(xml.contains("GMED Test Agentur"), "{xml}");
    assert!(!xml.contains("Umbenannte Agentur"), "{xml}");

    // The stored row cannot be rewritten.
    let db_error =
        sqlx::query("UPDATE invoice_documents SET file_name = 'x.pdf' WHERE invoice_id = $1::uuid")
            .bind(&invoice_id)
            .execute(&pool)
            .await
            .unwrap_err();
    assert!(
        db_error.to_string().contains("cannot be changed"),
        "{db_error}"
    );

    // An invoice released before documents were stored gets its copy on the
    // first download, and that copy is served from then on.
    let legacy_id = seed_sent_invoice_direct(&pool, order_id, patient_id, admin_id, &tag).await;
    let (status, headers, first_bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{legacy_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(document_source(&headers), "stored-on-first-download");
    let (status, headers, second_bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{legacy_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(document_source(&headers), "stored");
    assert_eq!(first_bytes, second_bytes);
    let legacy_trigger: String = sqlx::query_scalar(
        "SELECT generation_trigger FROM invoice_documents WHERE invoice_id = $1",
    )
    .bind(legacy_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(legacy_trigger, "first_download");
}

#[tokio::test]
async fn patient_can_download_own_invoice_pdf() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-pdf-portal");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;

    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(
        &pool,
        order_id,
        "Portal-visible invoice line",
        210.0,
        "approved",
    )
    .await;

    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let patient_bearer = auth_header_for(patient_user_id, "patient");
    let quote = create_quote(&app, &pm_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_id,
        "final",
        "2026-05-30",
    )
    .await;
    let invoice_id = invoice["id"].as_str().unwrap();
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_bearer,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "sent");

    let (status, headers, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/me/invoices/{invoice_id}/pdf"),
        &patient_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("application/pdf")
    );
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.len() > 1_000);
    let pdf_text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(pdf_text.contains("Portal-visible invoice line"));
}

#[tokio::test]
async fn ceo_assistant_can_read_but_cannot_mutate_invoice_workspace() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-assistant");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;

    let billing_bearer = auth_header_for(billing_id, "billing");
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");

    let order_id = seed_order(&pool, patient_id, pm_id, &tag).await;
    seed_order_leistung(
        &pool,
        order_id,
        "Assistant-visible invoice line",
        210.0,
        "approved",
    )
    .await;
    let quote = create_quote(&app, &billing_bearer, order_id).await;
    let quote_id = quote["id"].as_str().unwrap();
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote_id,
        "final",
        "2026-05-30",
    )
    .await;
    let invoice_id = invoice["id"].as_str().unwrap().to_string();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices?patient_id={patient_id}"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 1);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["patient_id"], patient_id.to_string());

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/invoices"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/dunning"),
        &assistant_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.as_array().unwrap().is_empty());

    let (status, headers, bytes) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/pdf"),
        &assistant_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("application/pdf")
    );
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.len() > 1_000);

    for (method, path, payload) in [
        (
            "POST",
            format!("/api/v1/quotes/{quote_id}/invoices"),
            Some(json!({ "invoice_type": "interim" })),
        ),
        (
            "POST",
            format!("/api/v1/invoices/{invoice_id}/status"),
            Some(json!({ "status": "paid", "paid_amount": 249.90 })),
        ),
        (
            "POST",
            format!("/api/v1/invoices/{invoice_id}/dunning"),
            Some(json!({ "level": "first" })),
        ),
    ] {
        let (status, _) = json_request(&app, method, &path, &assistant_bearer, payload).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn sales_and_concierge_cannot_access_invoice_workspace() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-deny");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let sales_id = seed_user(&pool, &tag, "sales").await;
    let concierge_id = seed_user(&pool, &tag, "concierge").await;

    let sales_bearer = auth_header_for(sales_id, "sales");
    let concierge_bearer = auth_header_for(concierge_id, "concierge");

    for bearer in [&sales_bearer, &concierge_bearer] {
        let (status, _) = json_request(&app, "GET", "/api/v1/invoices", bearer, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/invoices"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// Internal notes (owner 2026-10-12): the printed remark goes to the customer,
/// the internal note stays with staff — never printed, never copied from the
/// quote, never in the portal, editable and audited after release. New
/// invoices from old lines print the German catalogue texts.
#[tokio::test]
async fn internal_notes_stay_with_staff_and_old_catalogue_lines_print_in_german() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };

    let tag = unique_tag("invoice-internal-note");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let assistant_id = seed_user(&pool, &tag, "ceo_assistant").await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let pm_bearer = auth_header_for(pm_id, "patient_manager");
    let billing_bearer = auth_header_for(billing_id, "billing");
    let assistant_bearer = auth_header_for(assistant_id, "ceo_assistant");
    let patient_bearer = auth_header_for(patient_user_id, "patient");

    // An order line created before the catalogue got German texts.
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(&pool, order_id, "Interpreter support", 95.0, "approved").await;

    let (status, quote) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &pm_bearer,
        Some(json!({
            "notes": "Bitte vor Behandlungsbeginn überweisen.",
            "internal_note": "  Angebot nur nach Rücksprache mit Ben Muster senden.  "
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{quote}");
    assert_eq!(
        quote["internal_note"],
        "Angebot nur nach Rücksprache mit Ben Muster senden."
    );
    let quote_id = quote["id"].as_str().unwrap().to_string();
    // The quote keeps the wording it was created with.
    assert_eq!(quote["line_items"][0]["description"], "Interpreter support");

    let quote_note_path = format!("/api/v1/quotes/{quote_id}/internal-note");
    let (status, updated_quote) = json_request(
        &app,
        "POST",
        &quote_note_path,
        &pm_bearer,
        Some(json!({ "internal_note": "Zahlung in zwei Raten zugesagt." })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated_quote}");
    assert_eq!(
        updated_quote["internal_note"],
        "Zahlung in zwei Raten zugesagt."
    );
    assert_eq!(
        updated_quote["notes"],
        "Bitte vor Behandlungsbeginn überweisen."
    );
    // A note is no new quote version.
    assert_eq!(updated_quote["version_count"], 1);
    let (status, _) = json_request(
        &app,
        "POST",
        &quote_note_path,
        &assistant_bearer,
        Some(json!({ "internal_note": "read-only role" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let quote_audit: (Value, Value) = sqlx::query_as(
        r#"SELECT old_value, new_value FROM audit_log
           WHERE action = 'update_quote_internal_note' AND entity_id = $1
           ORDER BY created_at DESC LIMIT 1"#,
    )
    .bind(Uuid::parse_str(&quote_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        quote_audit.0["internal_note"],
        "Angebot nur nach Rücksprache mit Ben Muster senden."
    );
    assert_eq!(
        quote_audit.1["internal_note"],
        "Zahlung in zwei Raten zugesagt."
    );

    // The invoice copies the printed remark, not the quote's internal note,
    // and prints the German catalogue name.
    let (status, draft) = json_request(
        &app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        &billing_bearer,
        Some(json!({ "invoice_type": "final", "internal_note": "Mahnung erst nach Rückruf." })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    assert_eq!(draft["notes"], "Bitte vor Behandlungsbeginn überweisen.");
    assert_eq!(draft["internal_note"], "Mahnung erst nach Rückruf.");
    assert_eq!(
        draft["line_items"][0]["description"],
        "Dolmetscherbetreuung"
    );
    let invoice_id = draft["id"].as_str().unwrap().to_string();

    // A draft prepared before the fix still carries the English text: the
    // release stores and prints the German one.
    sqlx::query(
        r#"UPDATE invoices
           SET line_items = jsonb_set(line_items, '{0,description}', '"Interpreter support"')
           WHERE id = $1"#,
    )
    .bind(Uuid::parse_str(&invoice_id).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let released = release_invoice(&app, &billing_bearer, &invoice_id).await;
    assert_eq!(
        released["line_items"][0]["description"],
        "Dolmetscherbetreuung"
    );
    let invoice_number = released["invoice_number"].as_str().unwrap().to_string();
    let (status, _, pdf) = binary_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/pdf"),
        &billing_bearer,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pdf_text = pdf_extract::extract_text_from_mem(&pdf).unwrap();
    assert!(pdf_text.contains("Dolmetscherbetreuung"), "{pdf_text}");
    assert!(!pdf_text.contains("Interpreter support"), "{pdf_text}");
    assert!(!pdf_text.contains("Rückruf"), "{pdf_text}");
    assert!(!pdf_text.contains("zwei Raten"), "{pdf_text}");

    // Editable after release: it is not part of the issued document.
    let invoice_note_path = format!("/api/v1/invoices/{invoice_id}/internal-note");
    let (status, noted) = json_request(
        &app,
        "POST",
        &invoice_note_path,
        &billing_bearer,
        Some(json!({ "internal_note": "Rückruf erfolgt, Zahlung zugesagt." })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{noted}");
    assert_eq!(noted["internal_note"], "Rückruf erfolgt, Zahlung zugesagt.");
    assert_eq!(noted["invoice_number"], invoice_number);
    assert_eq!(noted["status"], "sent");
    let invoice_audit: (Value, Value) = sqlx::query_as(
        r#"SELECT old_value, new_value FROM audit_log
           WHERE action = 'update_invoice_internal_note' AND entity_id = $1
           ORDER BY created_at DESC LIMIT 1"#,
    )
    .bind(Uuid::parse_str(&invoice_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        invoice_audit.0["internal_note"],
        "Mahnung erst nach Rückruf."
    );
    assert_eq!(
        invoice_audit.1["internal_note"],
        "Rückruf erfolgt, Zahlung zugesagt."
    );

    let (status, too_long) = json_request(
        &app,
        "POST",
        &invoice_note_path,
        &billing_bearer,
        Some(json!({ "internal_note": "x".repeat(4001) })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{too_long}");
    assert_eq!(too_long["error"], "internal_note_too_long");
    let (status, _) = json_request(
        &app,
        "POST",
        &invoice_note_path,
        &assistant_bearer,
        Some(json!({ "internal_note": "read-only role" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The patient portal never receives it.
    let (status, portal_invoice) = json_request(
        &app,
        "GET",
        &format!("/api/v1/me/invoices/{invoice_id}"),
        &patient_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{portal_invoice}");
    assert!(
        portal_invoice.get("internal_note").is_none(),
        "{portal_invoice}"
    );
    assert!(!portal_invoice.to_string().contains("Rückruf"));

    // Art. 15: the staff handler's data export carries the internal notes
    // (personal data about the patient); the patient's own portal export not.
    let (status, staff_export) = json_request(
        &app,
        "GET",
        &format!("/api/v1/admin/compliance/patient/{patient_id}/export?format=json"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{staff_export}");
    let exported_invoice = staff_export["invoices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|invoice| invoice["id"] == invoice_id.as_str())
        .expect("exported invoice");
    assert_eq!(
        exported_invoice["internal_note"],
        "Rückruf erfolgt, Zahlung zugesagt."
    );
    let exported_quote = staff_export["quotes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|quote| quote["id"] == quote_id.as_str())
        .expect("exported quote");
    assert_eq!(
        exported_quote["internal_note"],
        "Zahlung in zwei Raten zugesagt."
    );
    let (status, own_export) = json_request(
        &app,
        "GET",
        "/api/v1/me/export?format=json",
        &patient_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{own_export}");
    assert!(
        own_export["invoices"]
            .as_array()
            .unwrap()
            .iter()
            .all(|invoice| invoice.get("internal_note").is_none()),
        "{own_export}"
    );
    assert!(!own_export.to_string().contains("Rückruf"));
    assert!(!own_export.to_string().contains("zwei Raten"));

    // An empty note clears it.
    let (status, cleared) = json_request(
        &app,
        "POST",
        &invoice_note_path,
        &billing_bearer,
        Some(json!({ "internal_note": "   " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert!(cleared["internal_note"].is_null(), "{cleared}");
}

/// QA 2026-11-01 (T3): a decline takes back the overage only, staff and portal
/// counts agree, an overage without an order bills on the tariff's order and
/// the limits of a consumption are enforced.
#[tokio::test]
async fn package_decline_and_order_rules_keep_the_overage_billable() {
    let Some(context) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = context.app;
    let pool = context.pool;
    let admin_id = context.admin_id;
    let tag = unique_tag("package-decline");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    seed_patient_assignment(&pool, patient_id, billing_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;
    seed_order_leistung(
        &pool,
        order_id,
        "Package eligible service",
        100.0,
        "approved",
    )
    .await;
    let standard_profile_id: Uuid =
        sqlx::query_scalar("SELECT id FROM tax_profiles WHERE profile_key = 'standard_vat'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (status, package) = json_request(
        &app,
        "POST",
        "/api/v1/service-packages",
        &billing_bearer,
        Some(json!({
            "package_key": format!("pkg_{tag}"),
            "name": "Decline test",
            "base_price_net": 100,
            "items": [{
                "description": "Interpreter hour",
                "included_quantity": 5,
                "unit_label": "hour",
                "overage_unit_price_net": 50,
                "tax_profile_id": standard_profile_id
            }, {
                "description": "Concierge day",
                "included_quantity": 2,
                "unit_label": "day",
                "overage_unit_price_net": 10,
                "tax_profile_id": standard_profile_id,
                "requires_patient_approval": true
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{package}");
    let hour_item = package["items"][0]["id"].as_str().unwrap().to_string();
    let day_item = package["items"][1]["id"].as_str().unwrap().to_string();
    let (status, assigned) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/service-packages"),
        &billing_bearer,
        Some(json!({ "package_id": package["id"], "order_id": order_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{assigned}");
    let assigned_id = assigned["id"].as_str().unwrap().to_string();
    let consume = format!("/api/v1/patients/{patient_id}/service-packages/{assigned_id}/consume");
    let approval =
        format!("/api/v1/patients/{patient_id}/service-packages/{assigned_id}/overage-approval");
    let list_path = format!("/api/v1/patients/{patient_id}/service-packages");

    // A package with items takes no consumption without one.
    let (status, _) = json_request(
        &app,
        "POST",
        &consume,
        &billing_bearer,
        Some(json!({ "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    for quantity in [3, 3] {
        let (status, body) = json_request(
            &app,
            "POST",
            &consume,
            &billing_bearer,
            Some(json!({ "package_item_id": hour_item, "quantity": quantity })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, body) = json_request(&app, "GET", &list_path, &billing_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let line = |rows: &serde_json::Value, item: &str| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|row| row["package_item_id"].as_str() == Some(item))
            .unwrap()
            .clone()
    };
    assert_eq!(line(&body, &hour_item)["pending_overage_gross"], "59.5");

    let (status, decision) = json_request(
        &app,
        "POST",
        &approval,
        &billing_bearer,
        Some(json!({ "package_item_id": hour_item, "approval_status": "declined" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{decision}");
    assert_eq!(decision["updated_count"], 1);
    let audited: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM audit_log
           WHERE action = 'update_package_overage_approval' AND entity_id = $1"#,
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .expect("audit rows");
    assert_eq!(audited, 1);

    let (_, body) = json_request(&app, "GET", &list_path, &billing_bearer, None).await;
    let hours = line(&body, &hour_item);
    assert_eq!(hours["used_quantity"], "5");
    assert_eq!(hours["remaining_quantity"], "0");
    assert_eq!(hours["overage_quantity"], "0");
    assert_eq!(hours["declined_overage_quantity"], "1");

    // The quota stays spent; the next use is overage on the tariff's order,
    // although none was named.
    let (status, next) = json_request(
        &app,
        "POST",
        &consume,
        &billing_bearer,
        Some(json!({ "package_item_id": hour_item, "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{next}");
    assert_eq!(next["overage_quantity"], "1");
    let next_id = Uuid::parse_str(next["id"].as_str().unwrap()).unwrap();
    let stored_order: Option<Uuid> =
        sqlx::query_scalar("SELECT order_id FROM service_package_consumptions WHERE id = $1")
            .bind(next_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored_order, Some(order_id));
    // An older row without an order is billed on the tariff's order too.
    sqlx::query("UPDATE service_package_consumptions SET order_id = NULL WHERE id = $1")
        .bind(next_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = json_request(
        &app,
        "POST",
        &approval,
        &billing_bearer,
        Some(json!({ "package_item_id": hour_item, "approval_status": "approved" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // An approval without overage has a decision too; declined, it takes nothing.
    let (status, day) = json_request(
        &app,
        "POST",
        &consume,
        &billing_bearer,
        Some(json!({ "package_item_id": day_item, "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{day}");
    assert_eq!(day["approval_status"], "pending");
    assert_eq!(day["overage_quantity"], "0");
    let (status, decision) = json_request(
        &app,
        "POST",
        &approval,
        &billing_bearer,
        Some(json!({ "package_item_id": day_item, "approval_status": "declined" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{decision}");
    assert_eq!(decision["updated_count"], 1);
    let (_, body) = json_request(&app, "GET", &list_path, &billing_bearer, None).await;
    assert_eq!(line(&body, &day_item)["used_quantity"], "0");

    let quote = create_quote(&app, &billing_bearer, order_id).await;
    let invoice = create_sent_invoice(
        &app,
        &pool,
        &billing_bearer,
        quote["id"].as_str().unwrap(),
        "final",
        "2026-05-15",
    )
    .await;
    assert_eq!(invoice["total_gross"], "178.5");

    // Period and dates.
    let (status, _) = json_request(
        &app,
        "POST",
        &list_path,
        &billing_bearer,
        Some(json!({
            "package_id": package["id"],
            "starts_on": "2030-02-01",
            "ends_on": "2030-01-01",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, future) = json_request(
        &app,
        "POST",
        &list_path,
        &billing_bearer,
        Some(json!({ "package_id": package["id"], "starts_on": "2030-01-01" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{future}");
    let future_id = future["id"].as_str().unwrap();
    let unbound = format!("/api/v1/patients/{patient_id}/service-packages/{future_id}/consume");
    let (status, _) = json_request(
        &app,
        "POST",
        &unbound,
        &billing_bearer,
        Some(json!({ "package_item_id": hour_item, "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // No order at all: an overage could never be billed, included use can.
    sqlx::query("UPDATE patient_service_packages SET starts_on = NULL WHERE id = $1")
        .bind(Uuid::parse_str(future_id).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = json_request(
        &app,
        "POST",
        &unbound,
        &billing_bearer,
        Some(json!({ "package_item_id": hour_item, "quantity": 6 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = json_request(
        &app,
        "POST",
        &unbound,
        &billing_bearer,
        Some(json!({ "package_item_id": hour_item, "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Nothing is consumed on the tariff of a cancelled order.
    sqlx::query("UPDATE orders SET status = 'cancelled', cancelled_at = now() WHERE id = $1")
        .bind(order_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = json_request(
        &app,
        "POST",
        &consume,
        &billing_bearer,
        Some(json!({ "package_item_id": hour_item, "quantity": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}
