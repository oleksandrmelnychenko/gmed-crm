//! Mollie online payment (owner 2026-11-28): the key form, the patient's pay
//! button, the webhook booking and the pay link behind the invoice QR code,
//! against a stand-in Mollie API.

use crate::support;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Extension, Router};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;
use gmed_server::config::MailConfig;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";
const TEST_KEY: &str = "test_dHar4XY7LxsDOtmnkVtjNVWXLSlXsM";

fn bearer(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

fn tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

async fn call(
    app: &Router,
    method: &str,
    path: &str,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("Content-Type", "application/json");
    if let Some(bearer) = bearer {
        request = request.header("Authorization", bearer);
    }
    let request = request
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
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

async fn webhook(app: &Router, id: &str) -> StatusCode {
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/public/mollie/webhook")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(Body::from(format!("id={id}")))
        .unwrap();
    app.clone().oneshot(request).await.unwrap().status()
}

/// What the stand-in Mollie API created and reports.
#[derive(Clone, Default)]
struct FakeMollie {
    payments: Arc<Mutex<HashMap<String, Value>>>,
    created: Arc<Mutex<Vec<Value>>>,
    reads: Arc<Mutex<usize>>,
    captures: Arc<Mutex<Vec<String>>>,
    capture_succeeds: Arc<Mutex<bool>>,
}

impl FakeMollie {
    fn set_status(&self, id: &str, status: &str) {
        let mut payments = self.payments.lock().unwrap();
        let payment = payments.get_mut(id).unwrap();
        payment["status"] = json!(status);
        if status == "paid" {
            payment["paidAt"] = json!("2026-11-28T23:30:00+00:00");
        }
    }
    fn patch_payment(&self, id: &str, patch: Value) {
        let mut payments = self.payments.lock().unwrap();
        let payment = payments.get_mut(id).unwrap();
        if let (Some(dst), Some(src)) = (payment.as_object_mut(), patch.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
    }
    fn created_count(&self) -> usize {
        self.created.lock().unwrap().len()
    }
    fn last_created(&self) -> Value {
        self.created.lock().unwrap().last().cloned().unwrap()
    }
}

fn authorized(headers: &HeaderMap) -> bool {
    headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("Bearer test_") && !value.contains("Bad"))
}

async fn fake_methods(headers: HeaderMap) -> axum::response::Response {
    if !authorized(&headers) {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(json!({ "status": 401 })),
        )
            .into_response();
    }
    axum::Json(json!({ "_embedded": { "methods": [
        { "id": "creditcard", "description": "Card" },
        { "id": "paypal", "description": "PayPal" }
    ] } }))
    .into_response()
}

async fn fake_create(
    State(fake): State<FakeMollie>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> axum::response::Response {
    if !authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let body: Value = serde_json::from_slice(&body).unwrap();
    let mut created = fake.created.lock().unwrap();
    created.push(body.clone());
    let id = format!("tr_fake{}", created.len());
    let payment = json!({
        "id": id, "status": "open", "mode": "test",
        "amount": body["amount"], "metadata": body["metadata"],
        "_links": { "checkout": { "href": format!("https://mollie.test/checkout/{id}") } }
    });
    fake.payments.lock().unwrap().insert(id, payment.clone());
    (StatusCode::CREATED, axum::Json(payment)).into_response()
}

async fn fake_get(
    State(fake): State<FakeMollie>,
    Path(id): Path<String>,
) -> axum::response::Response {
    *fake.reads.lock().unwrap() += 1;
    match fake.payments.lock().unwrap().get(&id) {
        Some(payment) => axum::Json(payment.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn fake_capture(
    State(fake): State<FakeMollie>,
    Path(id): Path<String>,
) -> axum::response::Response {
    fake.captures.lock().unwrap().push(id.clone());
    if *fake.capture_succeeds.lock().unwrap() {
        fake.set_status(&id, "paid");
        return (StatusCode::CREATED, axum::Json(json!({ "id": "cpt_1" }))).into_response();
    }
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        axum::Json(json!({ "detail": "Manual capture not allowed here" })),
    )
        .into_response()
}

async fn start_fake_mollie() -> (String, FakeMollie) {
    let fake = FakeMollie::default();
    let router = Router::new()
        .route("/methods", get(fake_methods))
        .route("/payments", post(fake_create))
        .route("/payments/{id}", get(fake_get))
        .route("/payments/{id}/captures", post(fake_capture))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    (format!("http://{address}"), fake)
}

/// The connection is one row per database: the tests of this file take turns.
static CONNECTION_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Ctx {
    _turn: tokio::sync::MutexGuard<'static, ()>,
    /// Owns the test database; dropping it drops the database.
    _suite: support::TestSuiteContext,
    state: gmed_server::state::AppState,
    app: Router,
    pool: PgPool,
    admin_id: Uuid,
    ceo: String,
    fake: FakeMollie,
}

async fn context(console_url: &str) -> Option<Ctx> {
    let turn = CONNECTION_LOCK.lock().await;
    let suite = support::suite_context(TEST_SECRET).await?;
    let (api_url, fake) = start_fake_mollie().await;
    let state = suite
        .state
        .clone()
        .with_mailer(MailConfig {
            console_url: Some(console_url.into()),
            ..MailConfig::default()
        })
        .with_mollie_api_url(Some(api_url));
    let app = gmed_server::build_app(state.clone()).layer(Extension(ConnectInfo(
        SocketAddr::from(([127, 0, 0, 1], 41100)),
    )));
    // One connection for the whole database: tests of this file share it.
    sqlx::query("DELETE FROM mollie_provider_connection")
        .execute(&suite.pool)
        .await
        .unwrap();
    Some(Ctx {
        _turn: turn,
        ceo: bearer(suite.admin_id, "ceo"),
        state,
        app,
        pool: suite.pool.clone(),
        admin_id: suite.admin_id,
        fake,
        _suite: suite,
    })
}

async fn connect(ctx: &Ctx) {
    let (status, body) = call(
        &ctx.app,
        "POST",
        "/api/v1/payments/mollie/connection",
        Some(&ctx.ceo),
        Some(json!({ "api_key": TEST_KEY })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3) RETURNING id"#,
    )
    .bind(format!("{tag}-{role}@example.com"))
    .bind(format!("{role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A patient with a portal login and one released invoice of 119.00.
struct Seeded {
    patient_user: Uuid,
    invoice_id: Uuid,
    order_id: Uuid,
    patient_id: Uuid,
}

async fn seed_patient_invoice(ctx: &Ctx, tag: &str) -> Seeded {
    let pool = &ctx.pool;
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by,
                                 address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Mollie', 'Zahler', '1990-01-01', 'diverse', $2,
                   'Teststraße 1', '10115', 'Berlin', 'Deutschland')
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(ctx.admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let patient_user = seed_user(pool, tag, "patient").await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(patient_user)
    .bind(ctx.admin_id)
    .execute(pool)
    .await
    .unwrap();
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
           VALUES ($1, $2, 'execution', 'active', $3) RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(ctx.admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
                order_id, patient_id, invoice_number, invoice_type, status,
                due_date, total_net, total_vat, total_gross, paid_amount,
                line_items, portal_visible, hide_amounts_from_patient, created_by
           ) VALUES (
                $1, $2, $3, 'final', 'sent', CURRENT_DATE + 14, 100, 19, 119, 0,
                '[{"description":"Care","quantity":"1","unit_price":"100","vat_rate":"19","is_cost_passthrough":false,"line_net":"100","line_vat":"19","line_gross":"119"}]'::jsonb,
                true, false, $4
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-{tag}"))
    .bind(ctx.admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    Seeded {
        patient_user,
        invoice_id,
        order_id,
        patient_id,
    }
}

async fn mollie_payments_of(
    pool: &PgPool,
    invoice_id: Uuid,
) -> Vec<(String, Decimal, Option<String>)> {
    sqlx::query_as::<_, (String, Decimal, Option<String>)>(
        r#"SELECT payment_method, amount_gross, payment_reference
           FROM invoice_payment_transactions
           WHERE invoice_id = $1 AND transaction_type = 'payment'
           ORDER BY created_at"#,
    )
    .bind(invoice_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn ceo_saves_a_test_key_and_status_never_returns_it() {
    let Some(ctx) = context("https://console.example.com").await else {
        return;
    };
    let manager_id = seed_user(&ctx.pool, &tag("mollie-key"), "patient_manager").await;
    let manager = bearer(manager_id, "patient_manager");
    let (status, _) = call(
        &ctx.app,
        "GET",
        "/api/v1/payments/mollie/connection",
        Some(&manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &ctx.app,
        "POST",
        "/api/v1/payments/mollie/connection",
        Some(&manager),
        Some(json!({ "api_key": TEST_KEY })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, body) = call(
        &ctx.app,
        "POST",
        "/api/v1/payments/mollie/connection",
        Some(&ctx.ceo),
        Some(json!({ "api_key": "eu_live_notmollie" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "mollie_key_format");
    let (status, body) = call(
        &ctx.app,
        "POST",
        "/api/v1/payments/mollie/connection",
        Some(&ctx.ceo),
        Some(json!({ "api_key": "test_BadXY7LxsDOtmnkVtjNVWXLSlXsMab" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "mollie_key_invalid");

    connect(&ctx).await;
    let (status, body) = call(
        &ctx.app,
        "GET",
        "/api/v1/payments/mollie/connection",
        Some(&ctx.ceo),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["connected"], true);
    assert_eq!(body["mode"], "test");
    assert!(!body.to_string().contains(TEST_KEY), "{body}");
    let (status, body) = call(
        &ctx.app,
        "POST",
        "/api/v1/payments/mollie/connection/test",
        Some(&ctx.ceo),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["methods"], json!(["Card", "PayPal"]));

    let (status, body) = call(
        &ctx.app,
        "POST",
        "/api/v1/payments/mollie/connection/disconnect",
        Some(&ctx.ceo),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["connected"], false);
}

#[tokio::test]
async fn patient_pays_online_and_the_webhook_books_the_payment_once() {
    let Some(ctx) = context("https://console.example.com").await else {
        return;
    };
    let seeded = seed_patient_invoice(&ctx, &tag("mollie-pay")).await;
    let patient = bearer(seeded.patient_user, "patient");
    let invoice_id = seeded.invoice_id;

    // Not connected: no button, and the start is refused.
    let (_, list) = call(&ctx.app, "GET", "/api/v1/me/invoices", Some(&patient), None).await;
    assert_eq!(list[0]["online_payment_available"], false, "{list}");
    let start_path = format!("/api/v1/me/invoices/{invoice_id}/mollie-payment");
    let (status, body) = call(&ctx.app, "POST", &start_path, Some(&patient), None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");

    connect(&ctx).await;
    let (_, list) = call(&ctx.app, "GET", "/api/v1/me/invoices", Some(&patient), None).await;
    assert_eq!(list[0]["online_payment_available"], true, "{list}");
    let (_, detail) = call(
        &ctx.app,
        "GET",
        &format!("/api/v1/me/invoices/{invoice_id}"),
        Some(&patient),
        None,
    )
    .await;
    assert_eq!(detail["online_payment_available"], true);

    let (status, started) = call(&ctx.app, "POST", &start_path, Some(&patient), None).await;
    assert_eq!(status, StatusCode::OK, "{started}");
    assert!(
        started["checkout_url"]
            .as_str()
            .unwrap()
            .starts_with("https://mollie.test/checkout/")
    );
    let sent = ctx.fake.last_created();
    assert_eq!(
        sent["amount"],
        json!({ "currency": "EUR", "value": "119.00" })
    );
    assert_eq!(
        sent["webhookUrl"],
        "https://console.example.com/api/v1/public/mollie/webhook"
    );
    let payment_id = started["payment_id"].as_str().unwrap();
    assert_eq!(
        sent["redirectUrl"],
        format!("https://console.example.com/invoices?invoice={invoice_id}&mollie={payment_id}")
    );

    // A second click opens the same checkout.
    let (_, again) = call(&ctx.app, "POST", &start_path, Some(&patient), None).await;
    assert_eq!(again["payment_id"], started["payment_id"]);
    assert_eq!(ctx.fake.created_count(), 1);

    // Another patient's invoice is not found.
    let stranger = bearer(
        seed_user(&ctx.pool, &tag("mollie-stranger"), "patient").await,
        "patient",
    );
    let (status, _) = call(&ctx.app, "POST", &start_path, Some(&stranger), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Paid: two webhook calls and the return page book it once.
    ctx.fake.set_status("tr_fake1", "paid");
    assert_eq!(webhook(&ctx.app, "tr_fake1").await, StatusCode::OK);
    assert_eq!(webhook(&ctx.app, "tr_fake1").await, StatusCode::OK);
    let (status, polled) = call(
        &ctx.app,
        "GET",
        &format!("{start_path}/{payment_id}"),
        Some(&patient),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(polled["status"], "paid");
    let booked = mollie_payments_of(&ctx.pool, invoice_id).await;
    assert_eq!(
        booked,
        vec![(
            "mollie".to_string(),
            Decimal::new(11900, 2),
            Some("tr_fake1".to_string())
        )]
    );
    let (status_after, received_on): (String, chrono::NaiveDate) = sqlx::query_as(
        r#"SELECT invoice.status, payment.received_on
           FROM invoices invoice JOIN invoice_payment_transactions payment ON payment.invoice_id = invoice.id
           WHERE invoice.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(status_after, "paid");
    // 23:30 UTC is already the next day in Berlin.
    assert_eq!(
        received_on,
        chrono::NaiveDate::from_ymd_opt(2026, 11, 29).unwrap()
    );

    let (_, list) = call(&ctx.app, "GET", "/api/v1/me/invoices", Some(&patient), None).await;
    assert_eq!(list[0]["online_payment_available"], false);
    let (status, body) = call(&ctx.app, "POST", &start_path, Some(&patient), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // An id Mollie never heard of from GMED changes nothing.
    assert_eq!(webhook(&ctx.app, "tr_unknown").await, StatusCode::OK);
    assert_eq!(webhook(&ctx.app, "../etc").await, StatusCode::OK);
}

#[tokio::test]
async fn a_canceled_payment_books_nothing_and_a_changed_amount_books_what_mollie_took() {
    let Some(ctx) = context("https://console.example.com").await else {
        return;
    };
    connect(&ctx).await;
    let seeded = seed_patient_invoice(&ctx, &tag("mollie-cancel")).await;
    let patient = bearer(seeded.patient_user, "patient");
    let start_path = format!("/api/v1/me/invoices/{}/mollie-payment", seeded.invoice_id);
    let (_, first) = call(&ctx.app, "POST", &start_path, Some(&patient), None).await;
    let first_id = first["checkout_url"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    ctx.fake.set_status(&first_id, "canceled");
    assert_eq!(webhook(&ctx.app, &first_id).await, StatusCode::OK);
    assert!(
        mollie_payments_of(&ctx.pool, seeded.invoice_id)
            .await
            .is_empty()
    );

    // A canceled checkout is not reused.
    let (_, second) = call(&ctx.app, "POST", &start_path, Some(&patient), None).await;
    assert_ne!(second["payment_id"], first["payment_id"]);
    let second_id = second["checkout_url"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();

    // Billing books a bank transfer of 50 meanwhile; Mollie then takes 119.
    let billing_id = seed_user(&ctx.pool, &tag("mollie-billing"), "billing").await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(seeded.patient_id)
    .bind(billing_id)
    .bind(ctx.admin_id)
    .execute(&ctx.pool)
    .await
    .unwrap();
    let (status, body) = call(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{}/payments", seeded.invoice_id),
        Some(&bearer(billing_id, "billing")),
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": 50,
            "payment_method": "bank_transfer",
            "received_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    ctx.fake.set_status(&second_id, "paid");
    assert_eq!(webhook(&ctx.app, &second_id).await, StatusCode::OK);
    let booked = mollie_payments_of(&ctx.pool, seeded.invoice_id).await;
    assert_eq!(booked.len(), 2, "{booked:?}");
    assert_eq!(booked[1].0, "mollie");
    assert_eq!(booked[1].1, Decimal::new(11900, 2));
    let _ = seeded.order_id;
}

#[tokio::test]
async fn a_third_party_invoice_is_not_the_patients_to_pay_online() {
    let Some(ctx) = context("https://console.example.com").await else {
        return;
    };
    connect(&ctx).await;
    let seeded = seed_patient_invoice(&ctx, &tag("mollie-third")).await;
    sqlx::query("UPDATE orders SET payer_role = 'cost_bearer' WHERE id = $1")
        .bind(seeded.order_id)
        .execute(&ctx.pool)
        .await
        .unwrap();
    // The recipient is frozen at release: the third party's invoice is issued
    // to it from the start.
    let invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
                order_id, patient_id, invoice_number, invoice_type, status, due_date,
                total_net, total_vat, total_gross, paid_amount, line_items, portal_visible,
                hide_amounts_from_patient, recipient_snapshot, created_by)
           SELECT order_id, patient_id, invoice_number || '-KT', invoice_type, status, due_date,
                  total_net, total_vat, total_gross, 0, line_items, true, false,
                  '{"is_payer": true, "name": "Versicherung AG"}'::jsonb, created_by
           FROM invoices WHERE id = $1
           RETURNING id"#,
    )
    .bind(seeded.invoice_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let patient = bearer(seeded.patient_user, "patient");
    let (_, list) = call(&ctx.app, "GET", "/api/v1/me/invoices", Some(&patient), None).await;
    let row = list
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == invoice_id.to_string())
        .unwrap()
        .clone();
    assert_eq!(row["third_party_payer"], true, "{list}");
    assert_eq!(row["online_payment_available"], false);
    let (status, body) = call(
        &ctx.app,
        "POST",
        &format!("/api/v1/me/invoices/{invoice_id}/mollie-payment"),
        Some(&patient),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "invoice_not_payable_by_you");
    assert_eq!(ctx.fake.created_count(), 0);
}

#[tokio::test]
async fn the_pay_link_shows_number_and_amount_only_and_pays_without_sign_in() {
    let Some(ctx) = context("https://console.gmed-health.test").await else {
        return;
    };
    connect(&ctx).await;
    let seeded = seed_patient_invoice(&ctx, &tag("mollie-link")).await;
    let token = "ab".repeat(32);
    sqlx::query(
        "INSERT INTO invoice_pay_links (invoice_id, token_hash) VALUES ($1, sha256($2::bytea))",
    )
    .bind(seeded.invoice_id)
    .bind(token.as_bytes())
    .execute(&ctx.pool)
    .await
    .unwrap();
    let path = format!("/api/v1/public/pay/{token}");

    let (status, unknown) = call(
        &ctx.app,
        "GET",
        &format!("/api/v1/public/pay/{}", "cd".repeat(32)),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{unknown}");

    let (status, page) = call(&ctx.app, "GET", &path, None, None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    let mut keys = page
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    keys.sort();
    assert_eq!(
        keys,
        ["amount_to_pay", "currency", "invoice_number", "state"]
    );
    assert_eq!(page["amount_to_pay"], "119.00");
    assert_eq!(page["state"], "payable");

    let (status, started) = call(&ctx.app, "POST", &path, None, None).await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let sent = ctx.fake.last_created();
    // A .test console is not reachable for Mollie: no webhook, the page polls.
    assert!(sent.get("webhookUrl").is_none(), "{sent}");
    assert_eq!(
        sent["redirectUrl"],
        format!("https://console.gmed-health.test/pay/{token}?done=1")
    );

    // Paid (booked by the patient's own poll path or the webhook): the link
    // shows paid and takes no second payment.
    ctx.fake.set_status("tr_fake1", "paid");
    assert_eq!(webhook(&ctx.app, "tr_fake1").await, StatusCode::OK);
    let (_, page) = call(&ctx.app, "GET", &path, None, None).await;
    assert_eq!(page["state"], "paid");
    let (status, _) = call(&ctx.app, "POST", &path, None, None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let payments: Vec<(Option<Uuid>,)> =
        sqlx::query_as("SELECT created_by FROM mollie_payments WHERE invoice_id = $1")
            .bind(seeded.invoice_id)
            .fetch_all(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(payments, vec![(None,)]);

    // Mollie disconnected: printed links say online payment is unavailable.
    let other = seed_patient_invoice(&ctx, &tag("mollie-link-off")).await;
    let other_token = "ef".repeat(32);
    sqlx::query(
        "INSERT INTO invoice_pay_links (invoice_id, token_hash) VALUES ($1, sha256($2::bytea))",
    )
    .bind(other.invoice_id)
    .bind(other_token.as_bytes())
    .execute(&ctx.pool)
    .await
    .unwrap();
    call(
        &ctx.app,
        "POST",
        "/api/v1/payments/mollie/connection/disconnect",
        Some(&ctx.ceo),
        None,
    )
    .await;
    let (status, page) = call(
        &ctx.app,
        "GET",
        &format!("/api/v1/public/pay/{other_token}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["state"], "unavailable");
}

#[tokio::test]
async fn releasing_an_invoice_with_mollie_connected_stores_its_pay_link() {
    let Some(ctx) = context("https://console.example.com").await else {
        return;
    };
    let seeded = seed_patient_invoice(&ctx, &tag("mollie-release")).await;
    let draft = |pool: PgPool, seeded_invoice: Uuid| async move {
        sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO invoices (order_id, patient_id, invoice_type, status, total_net, total_vat,
                                     total_gross, line_items, portal_visible, created_by)
               SELECT order_id, patient_id, 'interim', 'draft', 100, 19, 119,
                      '[{"description":"Care","quantity":"1","unit_price":"100","vat_rate":"19","is_cost_passthrough":false,"line_net":"100","line_vat":"19","line_gross":"119"}]'::jsonb,
                      true, created_by
               FROM invoices WHERE id = $1
               RETURNING id"#,
        )
        .bind(seeded_invoice)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let release = |id: Uuid| {
        let app = ctx.app.clone();
        let ceo = ctx.ceo.clone();
        async move {
            call(
                &app,
                "POST",
                &format!("/api/v1/invoices/{id}/status"),
                Some(&ceo),
                Some(json!({ "status": "sent" })),
            )
            .await
        }
    };
    let links = |id: Uuid| {
        let pool = ctx.pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM invoice_pay_links WHERE invoice_id = $1",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };

    // Mollie not connected: the invoice is issued without a pay link.
    let without = draft(ctx.pool.clone(), seeded.invoice_id).await;
    let (status, body) = release(without).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(links(without).await, 0);

    connect(&ctx).await;
    let with = draft(ctx.pool.clone(), seeded.invoice_id).await;
    let (status, body) = release(with).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(links(with).await, 1);
}

#[tokio::test]
async fn the_production_console_takes_no_test_key() {
    let Some(ctx) = context("https://console.gmed-health.com").await else {
        return;
    };
    let (status, body) = call(
        &ctx.app,
        "POST",
        "/api/v1/payments/mollie/connection",
        Some(&ctx.ceo),
        Some(json!({ "api_key": TEST_KEY })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "mollie_test_key_on_production");
}

async fn booking_problem(pool: &PgPool, mollie_id: &str) -> Option<String> {
    sqlx::query_scalar("SELECT booking_problem FROM mollie_payments WHERE mollie_id = $1")
        .bind(mollie_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn money_paid_on_a_cancelled_invoice_is_noted_once_for_billing() {
    let Some(ctx) = context("https://console.example.com").await else {
        return;
    };
    connect(&ctx).await;
    let seeded = seed_patient_invoice(&ctx, &tag("mollie-closed")).await;
    let patient = bearer(seeded.patient_user, "patient");
    let (status, started) = call(
        &ctx.app,
        "POST",
        &format!("/api/v1/me/invoices/{}/mollie-payment", seeded.invoice_id),
        Some(&patient),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let (status, body) = call(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{}/status", seeded.invoice_id),
        Some(&ctx.ceo),
        Some(json!({ "status": "cancelled", "reason": "Falsch ausgestellt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    ctx.fake.set_status("tr_fake1", "paid");
    assert_eq!(webhook(&ctx.app, "tr_fake1").await, StatusCode::OK);
    assert_eq!(
        booking_problem(&ctx.pool, "tr_fake1").await.as_deref(),
        Some("invoice_closed")
    );
    assert!(
        mollie_payments_of(&ctx.pool, seeded.invoice_id)
            .await
            .is_empty()
    );
    // Decided: a retry asks Mollie nothing more.
    let reads = *ctx.fake.reads.lock().unwrap();
    assert_eq!(webhook(&ctx.app, "tr_fake1").await, StatusCode::OK);
    assert_eq!(*ctx.fake.reads.lock().unwrap(), reads);
}

#[tokio::test]
async fn a_payment_the_key_cannot_read_is_noted_and_booked_once_it_can() {
    let Some(ctx) = context("https://console.example.com").await else {
        return;
    };
    connect(&ctx).await;
    let seeded = seed_patient_invoice(&ctx, &tag("mollie-unverified")).await;
    let patient = bearer(seeded.patient_user, "patient");
    call(
        &ctx.app,
        "POST",
        &format!("/api/v1/me/invoices/{}/mollie-payment", seeded.invoice_id),
        Some(&patient),
        None,
    )
    .await;
    ctx.fake.set_status("tr_fake1", "paid");
    call(
        &ctx.app,
        "POST",
        "/api/v1/payments/mollie/connection/disconnect",
        Some(&ctx.ceo),
        None,
    )
    .await;
    // Mollie retries on the error.
    assert_eq!(
        webhook(&ctx.app, "tr_fake1").await,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        booking_problem(&ctx.pool, "tr_fake1").await.as_deref(),
        Some("unverified")
    );

    connect(&ctx).await;
    assert_eq!(webhook(&ctx.app, "tr_fake1").await, StatusCode::OK);
    assert_eq!(booking_problem(&ctx.pool, "tr_fake1").await, None);
    assert_eq!(
        mollie_payments_of(&ctx.pool, seeded.invoice_id).await.len(),
        1
    );
}

#[tokio::test]
async fn back_from_the_pay_link_checkout_the_page_reads_the_payment_and_hides_the_button() {
    // A .test console gets no webhook: only the page books the payment.
    let Some(ctx) = context("https://console.gmed-health.test").await else {
        return;
    };
    connect(&ctx).await;
    let seeded = seed_patient_invoice(&ctx, &tag("mollie-return")).await;
    let token = "12".repeat(32);
    sqlx::query(
        "INSERT INTO invoice_pay_links (invoice_id, token_hash) VALUES ($1, sha256($2::bytea))",
    )
    .bind(seeded.invoice_id)
    .bind(token.as_bytes())
    .execute(&ctx.pool)
    .await
    .unwrap();
    let path = format!("/api/v1/public/pay/{token}");
    let (status, _) = call(&ctx.app, "POST", &path, None, None).await;
    assert_eq!(status, StatusCode::OK);

    // An abandoned checkout keeps the button; right after the return it waits.
    let (_, page) = call(&ctx.app, "GET", &path, None, None).await;
    assert_eq!(page["state"], "payable");
    let (_, page) = call(&ctx.app, "GET", &format!("{path}?done=1"), None, None).await;
    assert_eq!(page["state"], "processing");
    let (status, _) = call(&ctx.app, "POST", &path, None, None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "an open checkout is reopened, not paid twice"
    );
    assert_eq!(ctx.fake.created_count(), 1);

    ctx.fake.set_status("tr_fake1", "pending");
    // Unauthenticated plain GET polls within the 10-second debounce window use
    // cached status instead of hammering Mollie on every reload (FIN-12).
    let (_, cached_page) = call(&ctx.app, "GET", &path, None, None).await;
    assert_eq!(cached_page["state"], "payable");

    // Once the debounce window elapses, plain GET polls sync Mollie again.
    sqlx::query("UPDATE mollie_payments SET last_synced_at = now() - interval '15 seconds' WHERE mollie_id = 'tr_fake1'")
        .execute(&ctx.pool)
        .await
        .unwrap();
    let (_, page) = call(&ctx.app, "GET", &path, None, None).await;
    assert_eq!(page["state"], "processing");

    ctx.fake.set_status("tr_fake1", "paid");
    let (_, page) = call(&ctx.app, "GET", &format!("{path}?done=1"), None, None).await;
    assert_eq!(page["state"], "paid");
    let booked = mollie_payments_of(&ctx.pool, seeded.invoice_id).await;
    assert_eq!(booked.len(), 1);
    let note: Option<String> =
        sqlx::query_scalar("SELECT note FROM invoice_payment_transactions WHERE invoice_id = $1")
            .bind(seeded.invoice_id)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(
        note.as_deref(),
        Some("Online-Zahlung über Mollie (Zahlungslink ohne Anmeldung)")
    );
}

#[tokio::test]
async fn non_production_console_refuses_a_live_key() {
    let Some(ctx) = context("https://console-dev.gmed-health.com").await else {
        return;
    };
    let (status, body) = call(
        &ctx.app,
        "POST",
        "/api/v1/payments/mollie/connection",
        Some(&ctx.ceo),
        Some(json!({ "api_key": "live_dHar4XY7LxsDOtmnkVtjNVWXLSlXsM" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "mollie_live_key_on_non_production");
}

#[tokio::test]
async fn chargebacks_external_refunds_and_authorized_payments_alert_billing_and_show_on_invoice() {
    let Some(ctx) = context("https://console.example.com").await else {
        return;
    };
    connect(&ctx).await;
    let seeded = seed_patient_invoice(&ctx, &tag("mollie-alerts")).await;
    let patient = bearer(seeded.patient_user, "patient");
    let start_path = format!("/api/v1/me/invoices/{}/mollie-payment", seeded.invoice_id);

    // 1. Authorized payment whose capture is refused flags billing and stays in progress.
    let (status, started) = call(&ctx.app, "POST", &start_path, Some(&patient), None).await;
    assert_eq!(status, StatusCode::OK, "{started}");
    ctx.fake.patch_payment(
        "tr_fake1",
        json!({ "status": "authorized", "captureMode": "manual" }),
    );
    assert_eq!(webhook(&ctx.app, "tr_fake1").await, StatusCode::OK);
    assert_eq!(ctx.fake.captures.lock().unwrap().len(), 1);
    assert_eq!(
        booking_problem(&ctx.pool, "tr_fake1").await.as_deref(),
        Some("authorized_capture_required")
    );
    // Starting another payment while authorized is blocked.
    let (status, conflict) = call(&ctx.app, "POST", &start_path, Some(&patient), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert_eq!(conflict["code"], "mollie_payment_in_progress");

    // 2. Once captured -> paid, booking clears `booking_problem` and books once.
    *ctx.fake.capture_succeeds.lock().unwrap() = true;
    assert_eq!(webhook(&ctx.app, "tr_fake1").await, StatusCode::OK);
    assert_eq!(booking_problem(&ctx.pool, "tr_fake1").await, None);
    assert_eq!(
        mollie_payments_of(&ctx.pool, seeded.invoice_id).await.len(),
        1
    );

    // 3. Post-booking webhook with chargeback & external refund alerts billing
    //    and appears in staff invoice detail (and never in patient detail).
    ctx.fake.patch_payment(
        "tr_fake1",
        json!({
            "amountChargedBack": { "value": "119.00", "currency": "EUR" },
            "amountRefunded": { "value": "10.00", "currency": "EUR" }
        }),
    );
    assert_eq!(webhook(&ctx.app, "tr_fake1").await, StatusCode::OK);
    let (status, staff_detail) = call(
        &ctx.app,
        "GET",
        &format!("/api/v1/invoices/{}", seeded.invoice_id),
        Some(&ctx.ceo),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{staff_detail}");
    let issues = staff_detail["mollie_issues"].as_array().unwrap();
    assert_eq!(issues.len(), 1, "{staff_detail}");
    assert_eq!(issues[0]["amount_charged_back"], "119");
    assert_eq!(issues[0]["amount_refunded"], "10");

    let (status, portal_detail) = call(
        &ctx.app,
        "GET",
        &format!("/api/v1/me/invoices/{}", seeded.invoice_id),
        Some(&patient),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        portal_detail.get("mollie_issues").is_none(),
        "{portal_detail}"
    );

    let alerts: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_notifications WHERE kind = 'mollie_payment_attention' AND entity_id = $1",
    )
    .bind(seeded.invoice_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert!(alerts >= 2, "expected billing/CEO alerts, got {alerts}");
}

#[tokio::test]
async fn mollie_payments_cannot_be_edited_but_manual_mollie_refunds_are_accepted() {
    let Some(ctx) = context("https://console.example.com").await else {
        return;
    };
    connect(&ctx).await;
    let seeded = seed_patient_invoice(&ctx, &tag("mollie-edit-refund")).await;
    let patient = bearer(seeded.patient_user, "patient");
    let start_path = format!("/api/v1/me/invoices/{}/mollie-payment", seeded.invoice_id);
    let (status, _) = call(&ctx.app, "POST", &start_path, Some(&patient), None).await;
    assert_eq!(status, StatusCode::OK);
    ctx.fake.patch_payment(
        "tr_fake1",
        json!({ "status": "paid", "paidAt": "2026-11-28T12:00:00+00:00" }),
    );
    assert_eq!(webhook(&ctx.app, "tr_fake1").await, StatusCode::OK);

    let payment_tx_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM invoice_payment_transactions WHERE invoice_id = $1 AND payment_method = 'mollie'",
    )
    .bind(seeded.invoice_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let (status, body) = call(
        &ctx.app,
        "POST",
        &format!(
            "/api/v1/invoices/{}/payments/{payment_tx_id}/correction",
            seeded.invoice_id
        ),
        Some(&ctx.ceo),
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": 119,
            "payment_method": "bank_transfer",
            "received_on": gmed_server::app_time::today().to_string(),
            "reason": "Should fail"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // Issue a credit note first so cash is refundable, then record a manual refund via `mollie`.
    let (status, cn) = call(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{}/credit-notes", seeded.invoice_id),
        Some(&ctx.ceo),
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": 50,
            "reason": "Partial refund",
            "issued_on": gmed_server::app_time::today().to_string(),
            "portal_visible": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{cn}");
    let (status, refund) = call(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{}/refunds", seeded.invoice_id),
        Some(&ctx.ceo),
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": 50,
            "payment_method": "mollie",
            "payment_reference": "re_test1",
            "refunded_on": gmed_server::app_time::today().to_string(),
            "reason": "Refunded in Mollie Dashboard"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{refund}");
}

#[tokio::test]
async fn expired_open_checkout_is_replaced_and_reconciler_books_missed_webhooks() {
    let Some(ctx) = context("https://console.example.com").await else {
        return;
    };
    connect(&ctx).await;
    let seeded = seed_patient_invoice(&ctx, &tag("mollie-reconcile")).await;
    let patient = bearer(seeded.patient_user, "patient");
    let start_path = format!("/api/v1/me/invoices/{}/mollie-payment", seeded.invoice_id);

    // Start checkout, cancel it in Mollie WITHOUT delivering a webhook:
    // clicking Pay again must verify with Mollie and create a fresh checkout.
    let (status, first) = call(&ctx.app, "POST", &start_path, Some(&patient), None).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    ctx.fake.set_status("tr_fake1", "canceled");
    let (status, second) = call(&ctx.app, "POST", &start_path, Some(&patient), None).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_ne!(second["payment_id"], first["payment_id"]);
    assert_eq!(ctx.fake.created_count(), 2);

    // Mark second checkout paid in Mollie without calling the webhook;
    // the background reconciler picks it up and books it.
    ctx.fake.set_status("tr_fake2", "paid");
    let reconciled =
        gmed_server::payments::mollie_payments::reconcile_pending_payments(&ctx.state, 0).await;
    assert_eq!(reconciled, 1);
    assert_eq!(
        mollie_payments_of(&ctx.pool, seeded.invoice_id).await.len(),
        1
    );
}

#[tokio::test]
async fn key_rotation_rewraps_mollie_connection_onto_the_new_active_key() {
    let Some(ctx) = context("https://console.example.com").await else {
        return;
    };
    connect(&ctx).await;
    let old_key_id: String =
        sqlx::query_scalar("SELECT key_id FROM mollie_provider_connection WHERE singleton")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    let rotated = gmed_server::crypto::KeyRegistry::from_pairs(
        vec![
            (old_key_id.clone(), [0u8; 32]),
            ("v2".to_string(), [7u8; 32]),
        ],
        "v2".to_string(),
    )
    .unwrap();
    let before = gmed_server::routes::key_rotation::collect_key_distribution(&ctx.pool, &rotated)
        .await
        .unwrap();
    assert_eq!(before["row_counts"][&old_key_id], 1);

    let report = gmed_server::routes::key_rotation::rewrap_messages(&ctx.pool, &rotated, 100)
        .await
        .unwrap();
    assert_eq!(report.remaining_old_rows, 0);
    let new_key_id: String =
        sqlx::query_scalar("SELECT key_id FROM mollie_provider_connection WHERE singleton")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(new_key_id, "v2");
}
