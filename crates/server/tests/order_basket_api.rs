use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

fn bearer(user_id: Uuid, role: &str) -> String {
    format!(
        "Bearer {}",
        jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap()
    )
}

async fn call(
    app: &axum::Router,
    method: &str,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", token)
        .header("Content-Type", "application/json")
        .body(body.map_or_else(Body::empty, |value| {
            Body::from(serde_json::to_vec(&value).unwrap())
        }))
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

fn money(value: &Value) -> Decimal {
    match value {
        Value::String(text) => text.parse().unwrap(),
        Value::Number(number) => number.to_string().parse().unwrap(),
        other => panic!("not a decimal: {other}"),
    }
}

fn dec(text: &str) -> Decimal {
    text.parse().unwrap()
}

fn today() -> chrono::NaiveDate {
    gmed_server::app_time::today()
}

fn days_ago(days: i64) -> String {
    (today() - chrono::Duration::days(days)).to_string()
}

fn days_ahead(days: i64) -> String {
    (today() + chrono::Duration::days(days)).to_string()
}

async fn seed_user(pool: &PgPool, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!(
        "basket-{role}-{}@example.test",
        Uuid::new_v4().simple()
    ))
    .bind(format!("Basket {role}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn catalog_id(pool: &PgPool, key: &str) -> Uuid {
    sqlx::query_scalar(
        r#"SELECT id FROM agency_service_catalog
           WHERE service_key = $1 AND is_active ORDER BY created_at LIMIT 1"#,
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|_| panic!("catalogue service {key} is seeded"))
}

struct Case {
    ctx: support::TestSuiteContext,
    ceo: String,
    manager_id: Uuid,
    manager: String,
    billing_id: Uuid,
    billing: String,
    concierge: String,
    interpreter_id: Uuid,
    interpreter: String,
    patient_id: Uuid,
    order_id: Uuid,
    planned_id: Uuid,
    quote_id: String,
    interpreter_hours: Uuid,
    treatment_organization: Uuid,
}

async fn case() -> Option<Case> {
    let ctx = support::suite_context(TEST_SECRET).await?;
    let ceo = bearer(ctx.admin_id, "ceo");
    sqlx::query(
        r#"INSERT INTO system_settings (key, value, description, updated_by)
           VALUES ('agency_tax_number', to_jsonb('143/999/00001'::text), 'tax', $1)
           ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value"#,
    )
    .bind(ctx.admin_id)
    .execute(&ctx.pool)
    .await
    .unwrap();
    let interpreter_hours = catalog_id(&ctx.pool, "interpreter_hours").await;
    let treatment_organization = catalog_id(&ctx.pool, "treatment_organization").await;
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, email, created_by,
                                 address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Korb', 'Beispiel', '1979-04-02', 'female', $2, $3,
                   'Hauptstraße 3', '80331', 'München', 'DE')
           RETURNING id"#,
    )
    .bind(format!("P-KORB-{}", Uuid::new_v4().simple()))
    .bind(format!("korb-{}@example.com", Uuid::new_v4().simple()))
    .bind(ctx.admin_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let manager_id = seed_user(&ctx.pool, "patient_manager").await;
    let billing_id = seed_user(&ctx.pool, "billing").await;
    let concierge_id = seed_user(&ctx.pool, "concierge").await;
    let interpreter_id = seed_user(&ctx.pool, "interpreter").await;
    for user_id in [manager_id, billing_id, concierge_id, interpreter_id] {
        sqlx::query(
            "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
        )
        .bind(patient_id)
        .bind(user_id)
        .bind(ctx.admin_id)
        .execute(&ctx.pool)
        .await
        .unwrap();
    }
    let (status, order) = call(
        &ctx.app,
        "POST",
        "/api/v1/orders",
        &ceo,
        Some(json!({
            "patient_id": patient_id,
            "needs_description": "Begleitung",
            "date_from": days_ago(10),
            "date_to": days_ahead(10),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{order:?}");
    let order_id = Uuid::parse_str(order["id"].as_str().unwrap()).unwrap();
    let planned_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
               agency_service_id
           ) VALUES ($1, $2, 'Dolmetscherbetreuung', 4, 95, 'EUR', 19, $3)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(interpreter_hours)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let (status, quote) = call(
        &ctx.app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        &ceo,
        Some(json!({ "notes": "Angebot" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{quote:?}");
    Some(Case {
        ceo,
        manager: bearer(manager_id, "patient_manager"),
        manager_id,
        billing: bearer(billing_id, "billing"),
        billing_id,
        concierge: bearer(concierge_id, "concierge"),
        interpreter: bearer(interpreter_id, "interpreter"),
        interpreter_id,
        patient_id,
        order_id,
        planned_id,
        quote_id: quote["id"].as_str().unwrap().to_string(),
        interpreter_hours,
        treatment_organization,
        ctx,
    })
}

impl Case {
    async fn add(&self, token: &str, body: Value) -> (StatusCode, Value) {
        call(
            &self.ctx.app,
            "POST",
            &format!("/api/v1/orders/{}/basket", self.order_id),
            token,
            Some(body),
        )
        .await
    }

    async fn add_ok(&self, token: &str, body: Value) -> Uuid {
        let (status, created) = self.add(token, body).await;
        assert_eq!(status, StatusCode::CREATED, "{created:?}");
        Uuid::parse_str(created["id"].as_str().unwrap()).unwrap()
    }

    async fn basket(&self, token: &str) -> Value {
        let (status, basket) = call(
            &self.ctx.app,
            "GET",
            &format!("/api/v1/orders/{}/basket", self.order_id),
            token,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{basket:?}");
        basket
    }

    async fn patch(&self, token: &str, line: Uuid, body: Value) -> (StatusCode, Value) {
        call(
            &self.ctx.app,
            "PATCH",
            &format!("/api/v1/orders/{}/basket/{line}", self.order_id),
            token,
            Some(body),
        )
        .await
    }

    async fn delete(&self, token: &str, line: Uuid) -> (StatusCode, Value) {
        call(
            &self.ctx.app,
            "DELETE",
            &format!("/api/v1/orders/{}/basket/{line}", self.order_id),
            token,
            Some(json!({ "reason": "Doppelt erfasst" })),
        )
        .await
    }

    async fn signed(&self) -> bool {
        sqlx::query_scalar("SELECT signed_patient FROM orders WHERE id = $1")
            .bind(self.order_id)
            .fetch_one(&self.ctx.pool)
            .await
            .unwrap()
    }

    async fn sign(&self) {
        sqlx::query(
            r#"UPDATE orders
               SET signed_patient = true, signed_agency = true,
                   signed_patient_at = now(), signed_agency_at = now(), signed_at = now()
               WHERE id = $1"#,
        )
        .bind(self.order_id)
        .execute(&self.ctx.pool)
        .await
        .unwrap();
    }

    async fn seed_document(&self, name: &str) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            r#"INSERT INTO documents (
                   id, version_root_document_id, auto_name, art, category, uploaded_by,
                   patient_id, order_id, is_medical, mime_type
               ) VALUES ($1, $1, $2, 'invoice_document', 'finance', $3, $4, $5, false,
                         'application/pdf')"#,
        )
        .bind(id)
        .bind(name)
        .bind(self.ctx.admin_id)
        .bind(self.patient_id)
        .bind(self.order_id)
        .execute(&self.ctx.pool)
        .await
        .unwrap();
        id
    }
}

fn item(basket: &Value, id: Uuid) -> &Value {
    basket["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id.to_string())
        .unwrap_or_else(|| panic!("no basket item {id}: {basket:?}"))
}

fn has_item(basket: &Value, id: Uuid) -> bool {
    basket["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == id.to_string())
}

#[tokio::test]
async fn a_service_over_a_period_is_in_the_basket_with_its_note_performer_and_sums() {
    let Some(case) = case().await else {
        return;
    };
    let request_id = Uuid::new_v4();
    let organisation = json!({
        "request_id": request_id,
        "kind": "service",
        "agency_service_id": case.treatment_organization,
        "quantity": 1,
        "service_date": days_ago(1),
        "service_date_to": days_ahead(7),
        "invoice_note": "Organisation des Klinikaufenthalts",
    });
    let organisation_id = case.add_ok(&case.manager, organisation.clone()).await;
    let (status, again) = case.add(&case.manager, organisation).await;
    assert_eq!(status, StatusCode::OK, "{again:?}");
    assert_eq!(again["id"], organisation_id.to_string());
    assert_eq!(again["duplicate"], true);

    let hours_id = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "service",
                "agency_service_id": case.interpreter_hours,
                "quantity": "5",
                "unit_price": "80,00",
                "service_date": days_ago(2),
                "performed_by": case.interpreter_id,
            }),
        )
        .await;

    let (status, _) = case
        .add(
            &case.manager,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 1, "service_date": days_ahead(1) }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = case
        .add(
            &case.manager,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 1, "service_date": days_ago(1), "service_date_to": days_ago(3) }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let basket = case.basket(&case.billing).await;
    assert!(
        !has_item(&basket, case.planned_id),
        "planned is no basket item"
    );
    let organisation = item(&basket, organisation_id);
    assert_eq!(organisation["service_date"], days_ago(1));
    assert_eq!(organisation["service_date_to"], days_ahead(7));
    assert_eq!(
        organisation["invoice_note"],
        "Organisation des Klinikaufenthalts"
    );
    assert_eq!(organisation["status"], "delivered");
    assert_eq!(organisation["source"], "basket");
    assert_eq!(organisation["performed_by"], case.manager_id.to_string());
    assert_eq!(organisation["added_by"], case.manager_id.to_string());
    let hours = item(&basket, hours_id);
    assert_eq!(money(&hours["quantity"]), dec("5"));
    assert_eq!(money(&hours["unit_price"]), dec("80"));
    assert_eq!(money(&hours["net"]), dec("400"));
    assert_eq!(money(&hours["vat"]), dec("76"));
    assert_eq!(hours["performed_by"], case.interpreter_id.to_string());

    let expected_gross = money(&organisation["gross"]) + dec("476");
    assert_eq!(
        money(&basket["sums"]["services"]["gross"]),
        expected_gross,
        "{basket:?}"
    );
    assert_eq!(
        money(&basket["sums"]["kostenuebernahme"]["gross"]),
        dec("0")
    );
    assert_eq!(money(&basket["sums"]["total_gross"]), expected_gross);

    let performed: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_leistungen WHERE order_id = $1 AND performed_by = $2",
    )
    .bind(case.order_id)
    .bind(case.interpreter_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(performed, 1);

    let (status, body) = case
        .patch(
            &case.manager,
            hours_id,
            json!({ "service_date": days_ago(3), "quantity": "4,5", "performed_by": case.manager_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let basket = case.basket(&case.manager).await;
    let hours = item(&basket, hours_id);
    assert_eq!(hours["service_date"], days_ago(3));
    assert_eq!(money(&hours["quantity"]), dec("4.5"));
    assert_eq!(hours["performed_by"], case.manager_id.to_string());

    let (status, body) = case
        .patch(&case.manager, hours_id, json!({ "performed_by": null }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let basket = case.basket(&case.manager).await;
    let hours = item(&basket, hours_id);
    assert!(hours["performed_by"].is_null(), "{hours:?}");
    assert_eq!(money(&hours["quantity"]), dec("4.5"));
}

#[tokio::test]
async fn a_kostenuebernahme_files_its_supplier_invoice_and_keeps_the_signature() {
    let Some(case) = case().await else {
        return;
    };
    case.sign().await;
    let document_id = case.seed_document("Apotheke Rechnung 4711.pdf").await;
    let outlay = json!({
        "request_id": Uuid::new_v4(),
        "kind": "kostenuebernahme",
        "description": "Apotheke am Markt, Rechnung 4711",
        "amount_gross": "123,45",
        "paid_on": days_ago(1),
        "outlay_kind": "patient_invoice",
        "document_id": document_id,
        "invoice_note": "Medikamente laut Rezept",
    });
    let mut without_kind = outlay.clone();
    without_kind["outlay_kind"] = Value::Null;
    let (status, body) = case.add(&case.billing, without_kind).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
    assert_eq!(body["error"], "outlay_kind_required");

    let (status, created) = case.add(&case.billing, outlay.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let outlay_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    assert_eq!(created["signature_reset"], false);
    let (status, again) = case.add(&case.billing, outlay).await;
    assert_eq!(status, StatusCode::OK, "{again:?}");
    assert_eq!(again["duplicate"], true);
    assert_eq!(again["id"], created["id"]);
    assert!(created["external_invoice_id"].is_string(), "{created:?}");
    assert_eq!(again["external_invoice_id"], created["external_invoice_id"]);
    assert!(case.signed().await, "a delivered fact keeps the signature");

    let line: (
        bool,
        Decimal,
        Decimal,
        Decimal,
        String,
        String,
        Option<Uuid>,
        Option<String>,
    ) = sqlx::query_as(
        r#"SELECT is_cost_passthrough, vat_rate, quantity, unit_price, description, status,
                      external_document_id, outlay_kind
               FROM order_leistungen WHERE id = $1"#,
    )
    .bind(outlay_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert!(line.0);
    assert_eq!(line.1, Decimal::ZERO);
    assert_eq!(line.2, Decimal::ONE);
    assert_eq!(line.3, dec("123.45"));
    assert_eq!(line.4, "Kostenübernahme: Apotheke am Markt, Rechnung 4711");
    assert_eq!(line.5, "delivered");
    assert_eq!(line.6, Some(document_id));
    assert_eq!(line.7.as_deref(), Some("patient_invoice"));

    let supplier: (Uuid, Decimal, Decimal, Decimal, String, Option<Uuid>) = sqlx::query_as(
        r#"SELECT id, amount_net, amount_vat, amount_gross, status, source_document_id
           FROM external_invoices WHERE order_leistung_id = $1"#,
    )
    .bind(outlay_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(supplier.1, dec("123.45"));
    assert_eq!(supplier.2, Decimal::ZERO);
    assert_eq!(supplier.3, dec("123.45"));
    assert_eq!(supplier.4, "received");
    assert_eq!(supplier.5, Some(document_id));

    let subcontractor_id = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "kostenuebernahme",
                "description": "Labor Subunternehmer",
                "amount_gross": 50,
                "outlay_kind": "subcontractor",
            }),
        )
        .await;
    let basket = case.basket(&case.billing).await;
    let outlay = item(&basket, outlay_id);
    assert_eq!(outlay["kind"], "kostenuebernahme");
    assert_eq!(money(&outlay["vat_rate"]), Decimal::ZERO);
    assert_eq!(money(&outlay["gross"]), dec("123.45"));
    assert_eq!(outlay["document_id"], document_id.to_string());
    assert_eq!(outlay["service_date"], days_ago(1));
    assert_eq!(
        money(&basket["sums"]["kostenuebernahme"]["gross"]),
        dec("173.45")
    );
    assert_eq!(
        money(&basket["sums"]["kostenuebernahme"]["vat"]),
        Decimal::ZERO
    );
    assert_eq!(
        money(&basket["sums"]["kostenuebernahme_patient_invoice"]["gross"]),
        dec("123.45")
    );
    assert_eq!(
        money(&basket["sums"]["kostenuebernahme_subcontractor"]["gross"]),
        dec("50")
    );

    let (status, body) = case
        .patch(
            &case.billing,
            outlay_id,
            json!({ "amount_gross": "120.00" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let amount: Decimal =
        sqlx::query_scalar("SELECT amount_gross FROM external_invoices WHERE id = $1")
            .bind(supplier.0)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(amount, dec("120.00"));
    let (status, _) = case
        .patch(&case.billing, outlay_id, json!({ "discount_percent": 10 }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let service_id = case
        .add_ok(
            &case.billing,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 2, "service_date": days_ago(1) }),
        )
        .await;
    let (status, body) = case
        .patch(
            &case.billing,
            service_id,
            json!({ "discount_percent": "10" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let (status, body) = call(
        &case.ctx.app,
        "POST",
        &format!(
            "/api/v1/orders/{}/leistungen/{service_id}/terms",
            case.order_id
        ),
        &case.billing,
        Some(json!({ "discount_percent": "15" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let (status, _) = call(
        &case.ctx.app,
        "POST",
        &format!(
            "/api/v1/orders/{}/leistungen/{service_id}/terms",
            case.order_id
        ),
        &case.billing,
        Some(json!({ "tax_profile_id": null })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(case.signed().await);

    let (status, body) = case.delete(&case.manager, service_id).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let (status, body) = case.delete(&case.billing, subcontractor_id).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let cancelled: String =
        sqlx::query_scalar("SELECT status FROM external_invoices WHERE order_leistung_id = $1")
            .bind(subcontractor_id)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(cancelled, "cancelled");
    assert!(case.signed().await, "basket changes keep the signature");
    let basket = case.basket(&case.manager).await;
    assert!(!has_item(&basket, service_id));
    assert!(!has_item(&basket, subcontractor_id));
}

#[tokio::test]
async fn billing_fills_the_basket_concierge_and_interpreter_do_not() {
    let Some(case) = case().await else {
        return;
    };
    let body = json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                       "quantity": 1, "service_date": days_ago(1) });
    let (status, _) = case.add(&case.concierge, body.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = case.add(&case.interpreter, body.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/orders/{}/basket", case.order_id),
        &case.interpreter,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let line = case.add_ok(&case.billing, body.clone()).await;
    let (status, _) = case
        .patch(&case.concierge, line, json!({ "invoice_note": "x" }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let added_by: Option<Uuid> =
        sqlx::query_scalar("SELECT basket_added_by FROM order_leistungen WHERE id = $1")
            .bind(line)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(added_by, Some(case.billing_id));
    case.add_ok(&case.ceo, body.clone()).await;
    sqlx::query("UPDATE orders SET status = 'completed' WHERE id = $1")
        .bind(case.order_id)
        .execute(&case.ctx.pool)
        .await
        .unwrap();
    let (status, added_on_completed) = case.add(&case.manager, body.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{added_on_completed:?}");
    sqlx::query(
        "UPDATE orders SET status = 'cancelled', cancelled_at = now(), cancellation_reason = 'Testfall' WHERE id = $1",
    )
        .bind(case.order_id)
        .execute(&case.ctx.pool)
        .await
        .unwrap();
    let (status, refused) = case.add(&case.manager, body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused:?}");
}

#[tokio::test]
async fn a_negative_price_or_amount_is_refused_and_nothing_is_stored() {
    let Some(case) = case().await else {
        return;
    };
    async fn counts(pool: &PgPool, order_id: Uuid) -> (i64, i64) {
        sqlx::query_as(
            r#"SELECT (SELECT COUNT(*) FROM order_leistungen WHERE order_id = $1),
                      (SELECT COUNT(*) FROM external_invoices WHERE order_id = $1)"#,
        )
        .bind(order_id)
        .fetch_one(pool)
        .await
        .unwrap()
    }
    let before = counts(&case.ctx.pool, case.order_id).await;
    for unit_price in [json!(-25), json!(-0.01), json!("-25"), json!("-25,00")] {
        let (status, body) = case
            .add(
                &case.manager,
                json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                        "quantity": 1, "unit_price": unit_price, "service_date": days_ago(1) }),
            )
            .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{unit_price}: {body:?}"
        );
    }
    let (status, body) = case
        .add(
            &case.manager,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": -2, "service_date": days_ago(1) }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
    let (status, body) = case
        .add(
            &case.billing,
            json!({ "kind": "kostenuebernahme", "description": "Apotheke am Markt",
                    "amount_gross": -45.10, "outlay_kind": "patient_invoice" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
    assert_eq!(counts(&case.ctx.pool, case.order_id).await, before);

    let service = case
        .add_ok(
            &case.manager,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 2, "unit_price": 80, "service_date": days_ago(1) }),
        )
        .await;
    let outlay = case
        .add_ok(
            &case.billing,
            json!({ "kind": "kostenuebernahme", "description": "Taxi Rechnung 7",
                    "amount_gross": "60,00", "outlay_kind": "patient_invoice" }),
        )
        .await;
    for change in [
        json!({ "unit_price": -10 }),
        json!({ "unit_price": "-10" }),
        json!({ "quantity": -1 }),
        json!({ "discount_percent": -5 }),
    ] {
        let (status, body) = case.patch(&case.manager, service, change.clone()).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{change}: {body:?}"
        );
    }
    let (status, body) = case
        .patch(&case.billing, outlay, json!({ "amount_gross": -60 }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
    let (status, body) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/orders/{}/basket/{service}/split", case.order_id),
        &case.billing,
        Some(json!({ "quantity": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");

    let stored: (Decimal, Decimal, Decimal) = sqlx::query_as(
        "SELECT quantity, unit_price, discount_percent FROM order_leistungen WHERE id = $1",
    )
    .bind(service)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(stored, (dec("2"), dec("80"), Decimal::ZERO));
    let (line_amount, supplier_amount): (Decimal, Decimal) = sqlx::query_as(
        r#"SELECT line.unit_price, external.amount_gross
           FROM order_leistungen line
           JOIN external_invoices external ON external.order_leistung_id = line.id
           WHERE line.id = $1"#,
    )
    .bind(outlay)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!((line_amount, supplier_amount), (dec("60"), dec("60")));
    let basket = case.basket(&case.billing).await;
    assert_eq!(money(&basket["sums"]["services"]["gross"]), dec("190.40"));
    assert_eq!(
        money(&basket["sums"]["kostenuebernahme"]["gross"]),
        dec("60")
    );
}

#[tokio::test]
async fn the_basket_is_billed_with_notes_and_periods_and_invoiced_items_stay() {
    let Some(case) = case().await else {
        return;
    };
    sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'approved', delivered_at = now(), approved_at = now()
           WHERE id = $1"#,
    )
    .bind(case.planned_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();
    let organisation = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "service",
                "agency_service_id": case.treatment_organization,
                "quantity": 1,
                "service_date": days_ago(2),
                "service_date_to": days_ahead(6),
                "invoice_note": "Organisation des Klinikaufenthalts",
            }),
        )
        .await;
    let outlay = case
        .add_ok(
            &case.billing,
            json!({
                "kind": "kostenuebernahme",
                "description": "Klinikum Rechnung 88",
                "amount_gross": "1000.10",
                "paid_on": days_ago(1),
                "outlay_kind": "subcontractor",
                "invoice_note": "Klinikum, Rechnung 88 vom Vortag",
            }),
        )
        .await;
    let covered = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "service",
                "agency_service_id": case.interpreter_hours,
                "quantity": 1,
                "service_date": days_ago(1),
                "performed_by": case.interpreter_id,
                "patient_billable": false,
                "not_billable_reason": "in der Organisation enthalten",
            }),
        )
        .await;

    let basket = case.basket(&case.billing).await;
    let internal = item(&basket, covered);
    assert_eq!(internal["patient_billable"], false);
    assert_eq!(
        internal["not_billable_reason"],
        "in der Organisation enthalten"
    );
    assert_eq!(
        money(&basket["sums"]["internal"]["gross"]),
        money(&internal["gross"])
    );
    assert_eq!(
        money(&basket["sums"]["total_gross"]),
        money(&item(&basket, organisation)["gross"])
            + money(&item(&basket, outlay)["gross"])
            + money(&item(&basket, case.planned_id)["gross"]),
        "{basket:?}"
    );

    let (status, quote) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/quotes/{}", case.quote_id),
        &case.billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{quote:?}");
    let offered = quote["delivered_services_outside_quote"]
        .as_array()
        .unwrap();
    let offered_ids = offered
        .iter()
        .map(|item| item["order_leistung_id"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert!(offered_ids.contains(&organisation.to_string()), "{quote:?}");
    assert!(offered_ids.contains(&outlay.to_string()), "{quote:?}");
    assert!(!offered_ids.contains(&covered.to_string()), "{quote:?}");
    let offered_organisation = offered
        .iter()
        .find(|item| item["order_leistung_id"] == organisation.to_string())
        .unwrap();
    assert_eq!(
        offered_organisation["invoice_note"],
        "Organisation des Klinikaufenthalts"
    );
    assert_eq!(offered_organisation["service_date_to"], days_ahead(6));

    let invoice_body = |services: Value| {
        json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "final",
            "line_items": [{ "line_index": 0, "quantity": 4 }],
            "external_invoice_ids": [],
            "order_services": services,
        })
    };
    let billing_invoices = format!("/api/v1/patients/{}/billing-invoices", case.patient_id);
    let (status, refused) = call(
        &case.ctx.app,
        "POST",
        &billing_invoices,
        &case.billing,
        Some(invoice_body(json!([
            { "order_leistung_id": covered, "quantity": 1 }
        ]))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused:?}");
    assert_eq!(refused["error"], "order_service_not_patient_billable");

    let (status, body) = case
        .patch(
            &case.billing,
            case.planned_id,
            json!({ "discount_percent": 5 }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body:?}");
    assert_eq!(body["error"], "basket_item_quoted_terms");
    let (status, body) = case
        .patch(
            &case.billing,
            case.planned_id,
            json!({ "patient_billable": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let (status, refused) = call(
        &case.ctx.app,
        "POST",
        &billing_invoices,
        &case.billing,
        Some(invoice_body(json!([]))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused:?}");
    assert_eq!(refused["error"], "order_service_not_patient_billable");
    let (status, body) = case
        .patch(
            &case.billing,
            case.planned_id,
            json!({ "patient_billable": true }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");

    let (status, invoice) = call(
        &case.ctx.app,
        "POST",
        &billing_invoices,
        &case.billing,
        Some(invoice_body(json!([
            { "order_leistung_id": organisation, "quantity": 1 },
            { "order_leistung_id": outlay, "quantity": 1 }
        ]))),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice:?}");
    assert_eq!(invoice["status"], "draft", "{invoice:?}");
    let invoice_id = invoice["id"].as_str().unwrap().to_string();
    let (status, detail) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &case.billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail:?}");
    let line = |service: Uuid| {
        detail["line_items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|line| line["source_order_leistung_id"] == service.to_string())
            .unwrap_or_else(|| panic!("no line of {service}: {detail:?}"))
            .clone()
    };
    let organisation_line = line(organisation);
    assert_eq!(
        organisation_line["comment"],
        "Organisation des Klinikaufenthalts"
    );
    assert_eq!(organisation_line["service_date"], days_ago(2));
    assert_eq!(organisation_line["service_date_to"], days_ahead(6));
    let outlay_line = line(outlay);
    assert_eq!(outlay_line["comment"], "Klinikum, Rechnung 88 vom Vortag");
    assert_eq!(money(&outlay_line["line_gross"]), dec("1000.10"));
    assert_eq!(money(&outlay_line["line_vat"]), Decimal::ZERO);
    assert_eq!(outlay_line["is_cost_passthrough"], true);

    let (status, body) = case
        .patch(&case.manager, organisation, json!({ "quantity": 2 }))
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body:?}");
    assert_eq!(body["error"], "basket_item_invoiced");
    let (status, _) = case.delete(&case.billing, outlay).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = case
        .patch(&case.billing, outlay, json!({ "patient_billable": false }))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let basket = case.basket(&case.billing).await;
    assert_eq!(item(&basket, organisation)["on_invoice"], true);
    assert_eq!(item(&basket, organisation)["editable"], false);
}

#[tokio::test]
async fn a_released_basket_invoice_prints_period_outlay_and_notes() {
    let Some(case) = case().await else {
        return;
    };
    let organisation = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "service",
                "agency_service_id": case.treatment_organization,
                "quantity": 1,
                "service_date": days_ago(2),
                "service_date_to": days_ahead(6),
                "invoice_note": "Organisation des Klinikaufenthalts",
            }),
        )
        .await;
    let outlay = case
        .add_ok(
            &case.billing,
            json!({
                "kind": "kostenuebernahme",
                "description": "Klinikum Rechnung 77",
                "amount_gross": "250,00",
                "paid_on": days_ago(1),
                "outlay_kind": "patient_invoice",
                "invoice_note": "Klinikum, Rechnung 77",
            }),
        )
        .await;
    let (status, invoice) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [
                { "order_leistung_id": organisation, "quantity": 1 },
                { "order_leistung_id": outlay, "quantity": 1 }
            ],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice:?}");
    let invoice_id = invoice["id"].as_str().unwrap().to_string();
    let (status, released) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &case.ceo,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released:?}");
    for line in [organisation, outlay] {
        let status: String =
            sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = $1")
                .bind(line)
                .fetch_one(&case.ctx.pool)
                .await
                .unwrap();
        assert_eq!(status, "invoiced");
    }
    let basket = case.basket(&case.billing).await;
    assert!(!has_item(&basket, organisation));
    assert!(!has_item(&basket, outlay));

    let request = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/invoices/{invoice_id}/pdf"))
        .header("Authorization", &case.ceo)
        .body(Body::empty())
        .unwrap();
    let response = case.ctx.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    let german = |day: String| {
        chrono::NaiveDate::parse_from_str(&day, "%Y-%m-%d")
            .unwrap()
            .format("%d.%m.%Y")
            .to_string()
    };
    assert!(text.contains(&german(days_ago(2))), "{text}");
    assert!(text.contains(&german(days_ahead(6))), "{text}");
    assert!(
        text.contains("Organisation des Klinikaufenthalts"),
        "{text}"
    );
    assert!(text.contains("Klinikum, Rechnung 77"), "{text}");
    assert!(text.contains("Kostenübernahme"), "{text}");
}

#[tokio::test]
async fn an_interim_bills_basket_items_without_an_estimate_line() {
    let Some(case) = case().await else {
        return;
    };
    let hours = case
        .add_ok(
            &case.manager,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 3, "service_date": days_ago(1),
                    "invoice_note": "Begleitung Kardiologie" }),
        )
        .await;
    let (status, invoice) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [{ "order_leistung_id": hours, "quantity": 3 }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice:?}");
    let lines = invoice["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{invoice:?}");
    assert_eq!(lines[0]["comment"], "Begleitung Kardiologie");
}

#[tokio::test]
async fn a_report_line_recorded_as_not_billed_stays_so_through_the_report_sync() {
    let Some(case) = case().await else {
        return;
    };
    let appointment_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO appointments (
                patient_id, appointment_type, title, date, time_start, time_end, status,
                created_by, order_id, interpreter_id, interpreter_response
           ) VALUES ($1, 'internal', 'Apotheke', $2, '08:00'::time, '09:00'::time, 'confirmed',
                     $3, $4, $5, 'accepted')
           RETURNING id"#,
    )
    .bind(case.patient_id)
    .bind(today() - chrono::Duration::days(1))
    .bind(case.ctx.admin_id)
    .bind(case.order_id)
    .bind(case.interpreter_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2,
               cancellation_reason = 'Testfall'
           WHERE id = $1"#,
    )
    .bind(case.planned_id)
    .bind(case.ctx.admin_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();
    let (status, body) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report"),
        &case.interpreter,
        Some(json!({ "hours": 1.0, "report_text": "Medikamente aus der Apotheke geholt" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    let (status, body) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/appointments/{appointment_id}/report/approve"),
        &case.ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let report_line: (Uuid, Option<Uuid>) = sqlx::query_as(
        r#"SELECT line.id, line.performed_by
           FROM order_leistungen line
           JOIN interpreter_reports report ON report.id = line.source_interpreter_report_id
           WHERE report.appointment_id = $1"#,
    )
    .bind(appointment_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(
        report_line.1,
        Some(case.interpreter_id),
        "the report's interpreter performed it"
    );

    let (status, body) = case
        .patch(
            &case.billing,
            report_line.0,
            json!({ "patient_billable": false, "not_billable_reason": "in der Organisation enthalten" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let (status, _) = case
        .patch(&case.billing, report_line.0, json!({ "quantity": 2 }))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    gmed_server::routes::appointments::run_interpreter_report_billing_sync_once(&case.ctx.state)
        .await
        .unwrap();
    let lines: Vec<(Uuid, bool, Decimal)> = sqlx::query_as(
        r#"SELECT id, patient_billable, quantity FROM order_leistungen
           WHERE order_id = $1 AND status <> 'cancelled'"#,
    )
    .bind(case.order_id)
    .fetch_all(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(lines, vec![(report_line.0, false, Decimal::ONE)]);

    let total: Option<Decimal> = sqlx::query_scalar("SELECT order_service_total_gross($1)")
        .bind(case.order_id)
        .fetch_one(&case.ctx.pool)
        .await
        .unwrap();
    assert_eq!(total, Some(Decimal::ZERO));
    let (status, quote) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/quotes/{}", case.quote_id),
        &case.billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{quote:?}");
    assert_eq!(quote["delivered_services_outside_quote"], json!([]));
    let report_hours: Decimal =
        sqlx::query_scalar("SELECT hours FROM interpreter_reports WHERE appointment_id = $1")
            .bind(appointment_id)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(report_hours, Decimal::ONE, "the report itself is untouched");
}

impl Case {
    async fn reported_line(&self, hours: f64, days_back: i64) -> (Uuid, Uuid) {
        sqlx::query(
            r#"UPDATE order_leistungen
               SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2,
                   cancellation_reason = 'Testfall'
               WHERE id = $1 AND status <> 'cancelled'"#,
        )
        .bind(self.planned_id)
        .bind(self.ctx.admin_id)
        .execute(&self.ctx.pool)
        .await
        .unwrap();
        let appointment_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO appointments (
                    patient_id, appointment_type, title, date, time_start, time_end, status,
                    created_by, order_id, interpreter_id, interpreter_response
               ) VALUES ($1, 'internal', 'Visite', $2, '08:00'::time, '13:00'::time, 'confirmed',
                         $3, $4, $5, 'accepted')
               RETURNING id"#,
        )
        .bind(self.patient_id)
        .bind(today() - chrono::Duration::days(days_back))
        .bind(self.ctx.admin_id)
        .bind(self.order_id)
        .bind(self.interpreter_id)
        .fetch_one(&self.ctx.pool)
        .await
        .unwrap();
        let (status, body) = call(
            &self.ctx.app,
            "POST",
            &format!("/api/v1/appointments/{appointment_id}/report"),
            &self.interpreter,
            Some(json!({ "hours": hours, "report_text": "Synthetischer Bericht" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body:?}");
        let (status, body) = call(
            &self.ctx.app,
            "POST",
            &format!("/api/v1/appointments/{appointment_id}/report/approve"),
            &self.ceo,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body:?}");
        let line: Uuid = sqlx::query_scalar(
            r#"SELECT line.id FROM order_leistungen line
               JOIN interpreter_reports report ON report.id = line.source_interpreter_report_id
               WHERE report.appointment_id = $1"#,
        )
        .bind(appointment_id)
        .fetch_one(&self.ctx.pool)
        .await
        .unwrap();
        (appointment_id, line)
    }

    async fn split(&self, line: Uuid, body: Value) -> (StatusCode, Value) {
        call(
            &self.ctx.app,
            "POST",
            &format!("/api/v1/orders/{}/basket/{line}/split", self.order_id),
            &self.billing,
            Some(body),
        )
        .await
    }
}

#[tokio::test]
async fn reported_hours_carry_the_day_of_the_visit_not_of_the_approval() {
    let Some(case) = case().await else {
        return;
    };
    let mut lines = Vec::new();
    for days_back in [2, 9, 5, 14] {
        let (_, line) = case.reported_line(2.0, days_back).await;
        lines.push((line, days_back));
    }

    // A visit supersedes both endpoints of a previously entered period.
    sqlx::query(
        "UPDATE order_leistungen SET service_date = $2, service_date_to = $3 WHERE id = $1",
    )
    .bind(lines[0].0)
    .bind(today() - chrono::Duration::days(4))
    .bind(today())
    .execute(&case.ctx.pool)
    .await
    .unwrap();

    let basket = case.basket(&case.billing).await;
    for (line, days_back) in &lines {
        assert_eq!(item(&basket, *line)["service_date"], days_ago(*days_back));
        assert!(item(&basket, *line)["service_date_to"].is_null());
    }
    let shown = basket["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["service_date"].as_str())
        .collect::<Vec<_>>();
    assert!(shown.is_sorted(), "{shown:?}");

    let (status, order) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/orders/{}", case.order_id),
        &case.manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order:?}");
    for (line, days_back) in &lines {
        let entry = order["leistungen"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["id"] == line.to_string())
            .unwrap();
        assert_eq!(entry["appointment_day"], days_ago(*days_back));
    }

    let (status, history) = call(
        &case.ctx.app,
        "GET",
        &format!(
            "/api/v1/patients/{}/timeline?entity_type=service",
            case.patient_id
        ),
        &case.manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{history:?}");
    for (line, days_back) in &lines {
        let event = history["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["entity_id"] == line.to_string())
            .unwrap();
        let happened_at =
            chrono::DateTime::parse_from_rfc3339(event["happened_at"].as_str().unwrap())
                .unwrap()
                .to_utc();
        assert_eq!(
            gmed_server::app_time::date_of(happened_at).to_string(),
            days_ago(*days_back),
            "{event:?}"
        );
    }

    let (status, queue) = call(
        &case.ctx.app,
        "GET",
        &format!(
            "/api/v1/basket-billing-queue?patient_id={}",
            case.patient_id
        ),
        &case.billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{queue:?}");
    assert_eq!(queue["items"][0]["first_day"], days_ago(14), "{queue:?}");
    assert_eq!(queue["items"][0]["last_day"], days_ago(2), "{queue:?}");
}

#[tokio::test]
async fn billing_part_of_reported_hours_splits_the_item_and_keeps_the_report() {
    let Some(case) = case().await else {
        return;
    };
    let (appointment_id, line) = case.reported_line(5.0, 1).await;

    let (status, body) = case.split(line, json!({ "quantity": 6 })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
    assert_eq!(body["error"], "basket_quantity_above_delivered");

    let (status, split) = case
        .split(line, json!({ "quantity": "4", "remainder": "open" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{split:?}");
    let rest = Uuid::parse_str(split["remainder_id"].as_str().unwrap()).unwrap();
    let basket = case.basket(&case.billing).await;
    assert_eq!(money(&item(&basket, line)["quantity"]), dec("4"));
    let rest_item = item(&basket, rest);
    assert_eq!(money(&rest_item["quantity"]), dec("1"));
    assert_eq!(rest_item["patient_billable"], true);
    assert_eq!(rest_item["service_date"], days_ago(1));
    assert_eq!(rest_item["performed_by"], case.interpreter_id.to_string());

    let invoice = |quantity: &str| {
        json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [{ "order_leistung_id": line, "quantity": quantity }],
        })
    };
    let path = format!("/api/v1/patients/{}/billing-invoices", case.patient_id);
    let (status, refused) = call(
        &case.ctx.app,
        "POST",
        &path,
        &case.billing,
        Some(invoice("5")),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused:?}");
    let (status, created) = call(
        &case.ctx.app,
        "POST",
        &path,
        &case.billing,
        Some(invoice("4")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");

    let (status, body) = case
        .patch(
            &case.billing,
            rest,
            json!({ "patient_billable": false, "not_billable_reason": "unbrauchbar" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");

    gmed_server::routes::appointments::run_interpreter_report_billing_sync_once(&case.ctx.state)
        .await
        .unwrap();
    let lines: Vec<(Uuid, Decimal, bool)> = sqlx::query_as(
        r#"SELECT id, quantity, patient_billable FROM order_leistungen
           WHERE order_id = $1 AND status <> 'cancelled' ORDER BY created_at, id"#,
    )
    .bind(case.order_id)
    .fetch_all(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(lines, vec![(line, dec("4"), true), (rest, dec("1"), false)]);
    let hours: Decimal =
        sqlx::query_scalar("SELECT hours FROM interpreter_reports WHERE appointment_id = $1")
            .bind(appointment_id)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(hours, dec("5"));

    let (_, second) = case.reported_line(2.0, 2).await;
    let second_quantity: Decimal =
        sqlx::query_scalar("SELECT quantity FROM order_leistungen WHERE id = $1")
            .bind(second)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(second_quantity, dec("2"));
}

#[tokio::test]
async fn the_rest_of_a_split_can_be_recorded_as_not_billed_at_once() {
    let Some(case) = case().await else {
        return;
    };
    let (_, line) = case.reported_line(5.0, 1).await;
    let (status, split) = case
        .split(
            line,
            json!({
                "quantity": 4,
                "remainder": "not_billable",
                "not_billable_reason": "Stunde unbrauchbar",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{split:?}");
    let rest = Uuid::parse_str(split["remainder_id"].as_str().unwrap()).unwrap();
    let basket = case.basket(&case.billing).await;
    let rest_item = item(&basket, rest);
    assert_eq!(rest_item["patient_billable"], false);
    assert_eq!(rest_item["not_billable_reason"], "Stunde unbrauchbar");
    assert_eq!(
        money(&basket["sums"]["internal"]["net"]),
        money(&rest_item["net"])
    );
}

#[tokio::test]
async fn basket_items_leave_the_accepted_estimate_current() {
    let Some(case) = case().await else {
        return;
    };
    sqlx::query("UPDATE quotes SET status = 'accepted' WHERE id = $1::uuid")
        .bind(&case.quote_id)
        .execute(&case.ctx.pool)
        .await
        .unwrap();
    let outdated = |order: &Value| order["process_gates"]["estimate_outdated"].clone();
    let order_path = format!("/api/v1/orders/{}", case.order_id);
    let (status, order) = call(&case.ctx.app, "GET", &order_path, &case.ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{order:?}");
    assert!(outdated(&order).is_null(), "{:?}", order["process_gates"]);

    case.add_ok(
        &case.manager,
        json!({
            "kind": "service",
            "agency_service_id": case.interpreter_hours,
            "quantity": "5",
            "service_date": days_ago(1),
        }),
    )
    .await;
    case.add_ok(
        &case.billing,
        json!({
            "kind": "kostenuebernahme",
            "description": "Apotheke (Testfall)",
            "document_id": case.seed_document("Apotheke Testfall.pdf").await,
            "amount_gross": "42,10",
            "outlay_kind": "patient_invoice",
        }),
    )
    .await;
    let (status, order) = call(&case.ctx.app, "GET", &order_path, &case.ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{order:?}");
    assert!(outdated(&order).is_null(), "{:?}", order["process_gates"]);
}

#[tokio::test]
async fn the_basket_billing_queue_lists_orders_with_unbilled_items() {
    let Some(case) = case().await else {
        return;
    };
    let queue_path = format!(
        "/api/v1/basket-billing-queue?patient_id={}",
        case.patient_id
    );
    let (status, empty) = call(&case.ctx.app, "GET", &queue_path, &case.billing, None).await;
    assert_eq!(status, StatusCode::OK, "{empty:?}");
    assert_eq!(empty["items"].as_array().unwrap().len(), 0, "{empty:?}");

    let hours = case
        .add_ok(
            &case.manager,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 2, "service_date": days_ago(3) }),
        )
        .await;
    case.add_ok(
        &case.manager,
        json!({ "kind": "kostenuebernahme", "description": "Radiologie",
                "amount_gross": "95.40", "paid_on": days_ago(2),
                "outlay_kind": "patient_invoice" }),
    )
    .await;
    case.add_ok(
        &case.manager,
        json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                "quantity": 1, "service_date": days_ago(1),
                "patient_billable": false, "not_billable_reason": "Inklusive" }),
    )
    .await;

    let (status, queue) = call(&case.ctx.app, "GET", &queue_path, &case.billing, None).await;
    assert_eq!(status, StatusCode::OK, "{queue:?}");
    let rows = queue["items"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{queue:?}");
    let row = &rows[0];
    assert_eq!(row["order_id"], case.order_id.to_string());
    assert_eq!(row["open_items"], 2, "{row:?}");
    assert_eq!(row["outlay_items"], 1, "{row:?}");
    let hours_gross = money(&item(&case.basket(&case.billing).await, hours)["gross"]);
    assert!(hours_gross > Decimal::ZERO);
    assert_eq!(money(&row["services_gross"]), hours_gross, "{row:?}");
    assert_eq!(money(&row["outlays_gross"]), dec("95.40"), "{row:?}");
    assert_eq!(
        money(&row["total_gross"]),
        hours_gross + dec("95.40"),
        "{row:?}"
    );
    assert_eq!(row["first_day"], days_ago(3));

    let (status, _) = call(&case.ctx.app, "GET", &queue_path, &case.manager, None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&case.ctx.app, "GET", &queue_path, &case.concierge, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let stranger = bearer(
        seed_user(&case.ctx.pool, "patient_manager").await,
        "patient_manager",
    );
    let (status, foreign) = call(&case.ctx.app, "GET", &queue_path, &stranger, None).await;
    assert_eq!(status, StatusCode::OK, "{foreign:?}");
    assert_eq!(foreign["items"].as_array().unwrap().len(), 0, "{foreign:?}");

    let (status, invoice) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [{ "order_leistung_id": hours, "quantity": 2 }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice:?}");
    let (_, after) = call(&case.ctx.app, "GET", &queue_path, &case.billing, None).await;
    let rows = after["items"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{after:?}");
    assert_eq!(rows[0]["open_items"], 1, "{after:?}");
    assert_eq!(money(&rows[0]["total_gross"]), dec("95.40"), "{after:?}");
}

#[tokio::test]
async fn an_interim_bills_a_concierge_service_of_the_basket_alone() {
    let Some(case) = case().await else {
        return;
    };
    let service_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO concierge_services (
               patient_id, order_id, service_kind, title, status, billing_status,
               currency, quantity, unit_price, starts_at, completed_at, created_by
           ) VALUES (
               $1, $2, 'transfer', 'Transfer Flughafen', 'completed', 'ready',
               'EUR', 1, 120, now() - interval '1 day', now(), $3
           )
           RETURNING id"#,
    )
    .bind(case.patient_id)
    .bind(case.order_id)
    .bind(case.ctx.admin_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    let basket = case.basket(&case.billing).await;
    let listed = item(&basket, service_id);
    assert_eq!(listed["source"], "concierge_service", "{listed:?}");
    assert_eq!(listed["on_invoice"], false, "{listed:?}");

    let (status, invoice) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [],
            "concierge_service_ids": [service_id],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice:?}");
    let lines = invoice["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{invoice:?}");
    assert_eq!(lines[0]["description"], "Transfer Flughafen", "{invoice:?}");
    let basket = case.basket(&case.billing).await;
    assert_eq!(item(&basket, service_id)["on_invoice"], true);

    let (status, refused) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused:?}");
}

#[tokio::test]
async fn an_advance_leaves_the_delivered_estimate_service_open_in_the_basket() {
    let Some(case) = case().await else {
        return;
    };
    let (status, advance) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/quotes/{}/invoices", case.quote_id),
        &case.billing,
        Some(json!({
            "invoice_type": "advance",
            "advance_basis": "positions",
            "line_items": [{ "line_index": 0, "quantity": 4 }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{advance:?}");
    assert_eq!(
        advance["line_items"][0]["source_order_leistung_id"],
        case.planned_id.to_string(),
        "{advance:?}"
    );
    sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'approved', delivered_at = now(), approved_at = now()
           WHERE id = $1"#,
    )
    .bind(case.planned_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();

    let basket = case.basket(&case.billing).await;
    let hours = item(&basket, case.planned_id);
    assert_eq!(hours["on_invoice"], false, "{hours:?}");
    assert_eq!(hours["editable"], true, "{hours:?}");
    let queue_path = format!(
        "/api/v1/basket-billing-queue?patient_id={}",
        case.patient_id
    );
    let (status, queue) = call(&case.ctx.app, "GET", &queue_path, &case.billing, None).await;
    assert_eq!(status, StatusCode::OK, "{queue:?}");
    let rows = queue["items"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{queue:?}");
    assert_eq!(rows[0]["open_items"], 1, "{queue:?}");
    let (status, body) = case
        .patch(
            &case.billing,
            case.planned_id,
            json!({ "invoice_note": "Begleitung am Aufnahmetag" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");

    let (status, interim) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": 4 }],
            "external_invoice_ids": [],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{interim:?}");
    let basket = case.basket(&case.billing).await;
    assert_eq!(item(&basket, case.planned_id)["on_invoice"], true);
    let (_, queue) = call(&case.ctx.app, "GET", &queue_path, &case.billing, None).await;
    assert_eq!(queue["items"].as_array().unwrap().len(), 0, "{queue:?}");
}

#[tokio::test]
async fn a_cancelled_order_settles_without_the_work_recorded_as_not_billed() {
    let Some(case) = case().await else {
        return;
    };
    let organisation = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "service",
                "agency_service_id": case.treatment_organization,
                "quantity": 1,
                "service_date": days_ago(2),
            }),
        )
        .await;
    let internal = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "service",
                "agency_service_id": case.interpreter_hours,
                "quantity": 1,
                "unit_price": "80,00",
                "service_date": days_ago(1),
                "patient_billable": false,
                "not_billable_reason": "in der Organisation enthalten",
            }),
        )
        .await;
    let basket = case.basket(&case.billing).await;
    let organisation_gross = money(&item(&basket, organisation)["gross"]);
    assert!(organisation_gross > Decimal::ZERO, "{basket:?}");

    let (status, cancelled) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/orders/{}/status", case.order_id),
        &case.ceo,
        Some(json!({ "status": "cancelled", "reason": "Patient reist ab" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled:?}");

    let settlement_path = format!("/api/v1/orders/{}/termination-settlement", case.order_id);
    let (status, settlement) = call(&case.ctx.app, "GET", &settlement_path, &case.ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{settlement:?}");
    assert_eq!(
        money(&settlement["current"]["accrued_gross"]),
        organisation_gross,
        "{settlement:?}"
    );
    assert!(
        !settlement.to_string().contains(&internal.to_string()),
        "{settlement:?}"
    );

    let (status, invoice) = call(
        &case.ctx.app,
        "POST",
        &format!("{settlement_path}/final-invoice"),
        &case.ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice:?}");
    assert_eq!(money(&invoice["total_gross"]), organisation_gross);
    assert!(
        !invoice["line_items"]
            .to_string()
            .contains(&internal.to_string()),
        "{invoice:?}"
    );
    let (status, released) = call(
        &case.ctx.app,
        "POST",
        &format!(
            "/api/v1/invoices/{}/status",
            invoice["id"].as_str().unwrap()
        ),
        &case.ceo,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released:?}");
    let statuses: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, status FROM order_leistungen WHERE id = ANY($1) ORDER BY created_at",
    )
    .bind(vec![organisation, internal])
    .fetch_all(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(
        statuses,
        vec![
            (organisation, "invoiced".to_string()),
            (internal, "delivered".to_string())
        ]
    );
}

#[tokio::test]
async fn the_day_of_a_period_item_cannot_pass_its_last_day() {
    let Some(case) = case().await else {
        return;
    };
    let organisation = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "service",
                "agency_service_id": case.treatment_organization,
                "quantity": 1,
                "service_date": days_ago(5),
                "service_date_to": days_ago(2),
            }),
        )
        .await;
    let path = format!(
        "/api/v1/orders/{}/leistungen/{organisation}/service-date",
        case.order_id
    );
    let (status, refused) = call(
        &case.ctx.app,
        "POST",
        &path,
        &case.manager,
        Some(json!({ "service_date": days_ago(1) })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused:?}");
    assert_eq!(refused["error"], "service_date_after_period");
    let (status, moved) = call(
        &case.ctx.app,
        "POST",
        &path,
        &case.manager,
        Some(json!({ "service_date": days_ago(3) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved:?}");
    let basket = case.basket(&case.manager).await;
    let organisation = item(&basket, organisation);
    assert_eq!(organisation["service_date"], days_ago(3));
    assert_eq!(organisation["service_date_to"], days_ago(2));
}

#[tokio::test]
async fn a_basket_kostenuebernahme_is_cancelled_only_in_the_basket() {
    let Some(case) = case().await else {
        return;
    };
    let outlay = case
        .add_ok(
            &case.billing,
            json!({
                "kind": "kostenuebernahme",
                "description": "Taxi Rechnung 12",
                "amount_gross": "60,00",
                "paid_on": days_ago(1),
                "outlay_kind": "patient_invoice",
            }),
        )
        .await;
    async fn supplier_status(pool: &PgPool, outlay: Uuid) -> String {
        sqlx::query_scalar("SELECT status FROM external_invoices WHERE order_leistung_id = $1")
            .bind(outlay)
            .fetch_one(pool)
            .await
            .unwrap()
    }
    let (status, refused) = call(
        &case.ctx.app,
        "POST",
        &format!(
            "/api/v1/orders/{}/leistungen/{outlay}/cancel",
            case.order_id
        ),
        &case.billing,
        Some(json!({ "reason": "Irrtum" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused:?}");
    assert_eq!(refused["error"], "basket_outlay_cancel_in_basket");
    assert_eq!(supplier_status(&case.ctx.pool, outlay).await, "received");
    assert!(has_item(&case.basket(&case.billing).await, outlay));

    let (status, removed) = case.delete(&case.billing, outlay).await;
    assert_eq!(status, StatusCode::OK, "{removed:?}");
    assert_eq!(supplier_status(&case.ctx.pool, outlay).await, "cancelled");
    assert!(!has_item(&case.basket(&case.billing).await, outlay));
}

#[tokio::test]
async fn the_supplier_invoice_of_a_basket_outlay_is_not_cancelled_apart_from_it() {
    let Some(case) = case().await else {
        return;
    };
    let (status, created) = case
        .add(
            &case.billing,
            json!({
                "kind": "kostenuebernahme",
                "description": "Sonnen-Apotheke, Rezept 5",
                "amount_gross": "45,10",
                "paid_on": days_ago(1),
                "outlay_kind": "patient_invoice",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let outlay = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    let supplier = Uuid::parse_str(created["external_invoice_id"].as_str().unwrap()).unwrap();
    async fn update_supplier(case: &Case, supplier: Uuid, body: Value) -> (StatusCode, Value) {
        call(
            &case.ctx.app,
            "POST",
            &format!(
                "/api/v1/orders/{}/external-invoices/{supplier}/update",
                case.order_id
            ),
            &case.billing,
            Some(body),
        )
        .await
    }
    async fn supplier_status(pool: &PgPool, supplier: Uuid) -> String {
        sqlx::query_scalar("SELECT status FROM external_invoices WHERE id = $1")
            .bind(supplier)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    for body in [
        json!({ "status": "cancelled" }),
        json!({ "status": "cancelled", "clear_order_leistung": true }),
    ] {
        let (status, refused) = update_supplier(&case, supplier, body.clone()).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}: {refused:?}");
        assert_eq!(refused["error"], "basket_outlay_cancel_in_basket");
    }
    assert_eq!(supplier_status(&case.ctx.pool, supplier).await, "received");
    let basket = case.basket(&case.billing).await;
    assert_eq!(
        item(&basket, outlay)["external_invoice_id"],
        supplier.to_string()
    );
    let (status, approved) =
        update_supplier(&case, supplier, json!({ "status": "approved" })).await;
    assert_eq!(status, StatusCode::OK, "{approved:?}");
    let (status, refused) =
        update_supplier(&case, supplier, json!({ "status": "cancelled" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused:?}");
    assert_eq!(refused["error"], "basket_outlay_cancel_in_basket");
    assert_eq!(supplier_status(&case.ctx.pool, supplier).await, "approved");

    let (status, invoice) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [{ "order_leistung_id": outlay, "quantity": 1 }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice:?}");
    let invoice_id = invoice["id"].as_str().unwrap().to_string();
    let (status, refused) =
        update_supplier(&case, supplier, json!({ "status": "cancelled" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused:?}");
    assert_eq!(refused["error"], "basket_outlay_supplier_invoice_billed");
    let (status, released) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &case.ceo,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released:?}");
    let (status, refused) =
        update_supplier(&case, supplier, json!({ "status": "cancelled" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused:?}");
    assert_eq!(refused["error"], "basket_outlay_supplier_invoice_billed");
    assert_eq!(supplier_status(&case.ctx.pool, supplier).await, "approved");
    let line_status: String =
        sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = $1")
            .bind(outlay)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(line_status, "invoiced");
}

#[tokio::test]
async fn concierge_receipts_and_unpriced_services_show_outside_the_basket_sums() {
    let Some(case) = case().await else {
        return;
    };
    let before = case.basket(&case.billing).await;
    assert_eq!(before["concierge_receipts"], json!([]), "{before:?}");
    assert_eq!(before["concierge_awaiting_price"], json!([]), "{before:?}");

    let unpriced: Uuid = sqlx::query_scalar(
        r#"INSERT INTO concierge_services (
               patient_id, order_id, service_kind, title, status, billing_status,
               currency, quantity, unit_price, starts_at, completed_at, created_by
           ) VALUES (
               $1, $2, 'transfer', 'Transfer Hotel', 'completed', 'ready',
               'EUR', 1, NULL, now() - interval '1 day', now(), $3
           )
           RETURNING id"#,
    )
    .bind(case.patient_id)
    .bind(case.order_id)
    .bind(case.ctx.admin_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    let task: Uuid = sqlx::query_scalar(
        r#"INSERT INTO tasks (title, assigned_to, assigned_by, patient_id, currency)
           VALUES ('Apothekengang', $1, $1, $2, 'EUR')
           RETURNING id"#,
    )
    .bind(case.ctx.admin_id)
    .bind(case.patient_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    let expense: Uuid = sqlx::query_scalar(
        r#"INSERT INTO concierge_expense_submissions (
               task_id, request_id, patient_id, order_id, vendor_name, expense_date,
               amount_net, amount_vat, amount_gross, currency, paid_by, service_delivered,
               payload_hash, submitted_by
           ) VALUES (
               $1, $2, $3, $4, 'Apotheke am Markt', CURRENT_DATE,
               42.02, 7.98, 50.00, 'EUR', 'unpaid', true,
               repeat('a', 64), $5
           )
           RETURNING id"#,
    )
    .bind(task)
    .bind(Uuid::new_v4())
    .bind(case.patient_id)
    .bind(case.order_id)
    .bind(case.ctx.admin_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    let receipt: Uuid = sqlx::query_scalar(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, external_invoice_number, invoice_date,
               amount_net, amount_vat, amount_gross, currency, status, paid_by,
               service_delivered, source_concierge_expense_id, supplier_name, created_by
           ) VALUES (
               $1, $2, $3, CURRENT_DATE,
               42.02, 7.98, 50.00, 'EUR', 'approved', 'unpaid',
               true, $4, 'Lieferant laut Beleg', $5
           )
           RETURNING id"#,
    )
    .bind(case.order_id)
    .bind(case.patient_id)
    .bind(format!("CON-{}", expense.simple()))
    .bind(expense)
    .bind(case.ctx.admin_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();

    let basket = case.basket(&case.billing).await;
    let receipts = basket["concierge_receipts"].as_array().unwrap();
    assert_eq!(receipts.len(), 1, "{basket:?}");
    let row = &receipts[0];
    assert_eq!(row["id"], receipt.to_string(), "{row:?}");
    assert!(row["date"].is_string(), "{row:?}");
    assert_eq!(row["description"], "Apothekengang", "{row:?}");
    // What the concierge wrote as done names the row instead of the task title.
    sqlx::query("UPDATE tasks SET work_summary = $2 WHERE id = $1")
        .bind(task)
        .bind("Medikament in der Apotheke gekauft")
        .execute(&case.ctx.pool)
        .await
        .unwrap();
    let named = case.basket(&case.billing).await;
    assert_eq!(
        named["concierge_receipts"][0]["description"], "Medikament in der Apotheke gekauft",
        "{named:?}"
    );
    assert_eq!(row["vendor_name"], "Apotheke am Markt", "{row:?}");
    assert_eq!(money(&row["amount_gross"]), dec("50.00"), "{row:?}");
    assert_eq!(row["currency"], "EUR", "{row:?}");
    assert_eq!(row["state"], "awaiting_rebilling", "{row:?}");
    assert!(row["invoice_number"].is_null(), "{row:?}");
    let waiting = basket["concierge_awaiting_price"].as_array().unwrap();
    assert_eq!(waiting.len(), 1, "{basket:?}");
    assert_eq!(waiting[0]["id"], unpriced.to_string(), "{waiting:?}");
    assert_eq!(waiting[0]["description"], "Transfer Hotel", "{waiting:?}");
    assert_eq!(waiting[0]["state"], "awaiting_price", "{waiting:?}");
    assert!(!has_item(&basket, receipt), "{basket:?}");
    assert!(!has_item(&basket, unpriced), "{basket:?}");
    assert_eq!(basket["sums"], before["sums"], "{basket:?}");

    let number = format!("RE-T719-{}", &receipt.simple().to_string()[..8]);
    let patient_invoice: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status,
               total_net, total_vat, total_gross, line_items, created_by
           ) VALUES ($1, $2, $3, 'interim', 'sent', 42.02, 7.98, 50.00, '[]'::jsonb, $4)
           RETURNING id"#,
    )
    .bind(case.order_id)
    .bind(case.patient_id)
    .bind(&number)
    .bind(case.ctx.admin_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO external_invoice_patient_invoice_allocations (
               external_invoice_id, patient_invoice_id, amount_gross, created_by
           ) VALUES ($1, $2, 50.00, $3)"#,
    )
    .bind(receipt)
    .bind(patient_invoice)
    .bind(case.ctx.admin_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();
    let basket = case.basket(&case.billing).await;
    let row = &basket["concierge_receipts"][0];
    assert_eq!(row["state"], "on_patient_invoice", "{row:?}");
    assert_eq!(row["invoice_id"], patient_invoice.to_string(), "{row:?}");
    assert_eq!(row["invoice_number"], number, "{row:?}");
    assert_eq!(row["invoice_status"], "sent", "{row:?}");
    assert_eq!(basket["sums"], before["sums"], "{basket:?}");

    let (status, _) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/orders/{}/basket", case.order_id),
        &case.concierge,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_new_estimate_leaves_out_work_recorded_as_not_billed() {
    let Some(case) = case().await else {
        return;
    };
    let internal = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "service",
                "agency_service_id": case.interpreter_hours,
                "quantity": 1,
                "unit_price": "80,00",
                "service_date": days_ago(1),
                "patient_billable": false,
                "not_billable_reason": "in der Organisation enthalten",
            }),
        )
        .await;
    let (status, quote) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/orders/{}/quotes", case.order_id),
        &case.ceo,
        Some(json!({ "notes": "Neue Fassung" })),
    )
    .await;
    assert!(status.is_success(), "{status} {quote:?}");
    let lines = quote["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{quote:?}");
    assert_eq!(
        lines[0]["source_order_leistung_id"],
        case.planned_id.to_string()
    );
    assert!(
        !quote["line_items"]
            .to_string()
            .contains(&internal.to_string())
    );
    let order_total: Decimal = sqlx::query_scalar("SELECT order_service_total_gross($1)")
        .bind(case.order_id)
        .fetch_one(&case.ctx.pool)
        .await
        .unwrap();
    assert_eq!(money(&quote["total_gross"]), order_total);
}

#[tokio::test]
async fn an_estimate_version_leaves_out_basket_items() {
    let Some(case) = case().await else {
        return;
    };
    sqlx::query("UPDATE quotes SET status = 'accepted' WHERE id = $1::uuid")
        .bind(&case.quote_id)
        .execute(&case.ctx.pool)
        .await
        .unwrap();
    let hours = case
        .add_ok(
            &case.manager,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 3, "service_date": days_ago(1) }),
        )
        .await;
    let outlay = case
        .add_ok(
            &case.billing,
            json!({ "kind": "kostenuebernahme", "description": "Apotheke (Testfall)",
                    "amount_gross": "42,10", "outlay_kind": "patient_invoice" }),
        )
        .await;
    let quotes = format!("/api/v1/orders/{}/quotes", case.order_id);
    let (status, kept) = call(
        &case.ctx.app,
        "POST",
        &quotes,
        &case.ceo,
        Some(json!({ "notes": "Angebot" })),
    )
    .await;
    assert!(status.is_success(), "{status} {kept:?}");
    assert_eq!(kept["id"], case.quote_id, "{kept:?}");
    assert_eq!(kept["status"], "accepted", "{kept:?}");

    let organisation: Uuid = sqlx::query_scalar(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
               agency_service_id
           ) VALUES ($1, $2, 'Organisation der Behandlung', 1, 300, 'EUR', 19, $3)
           RETURNING id"#,
    )
    .bind(case.order_id)
    .bind(case.patient_id)
    .bind(case.treatment_organization)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    let (status, next) = call(
        &case.ctx.app,
        "POST",
        &quotes,
        &case.ceo,
        Some(json!({ "notes": "Neue Fassung" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{next:?}");
    assert_ne!(next["id"], case.quote_id, "{next:?}");
    let mut listed = next["line_items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| {
            line["source_order_leistung_id"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect::<Vec<_>>();
    listed.sort();
    let mut planned = vec![case.planned_id.to_string(), organisation.to_string()];
    planned.sort();
    assert_eq!(listed, planned, "{next:?}");

    let (status, quote) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/quotes/{}", next["id"].as_str().unwrap()),
        &case.billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{quote:?}");
    let offered = quote["delivered_services_outside_quote"].to_string();
    assert!(offered.contains(&hours.to_string()), "{quote:?}");
    assert!(offered.contains(&outlay.to_string()), "{quote:?}");
}

#[tokio::test]
async fn a_basket_item_billed_on_an_older_estimate_is_not_billed_again() {
    let Some(case) = case().await else {
        return;
    };
    sqlx::query(
        "UPDATE order_leistungen SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2, cancellation_reason = 'Testfall' WHERE id = $1",
    )
    .bind(case.planned_id)
    .bind(case.ctx.admin_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();
    let hours = case
        .add_ok(
            &case.manager,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 3, "service_date": days_ago(1) }),
        )
        .await;
    let quotes = format!("/api/v1/orders/{}/quotes", case.order_id);
    let (status, basket_only) = call(
        &case.ctx.app,
        "POST",
        &quotes,
        &case.ceo,
        Some(json!({ "notes": "Nur Korb" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{basket_only:?}");
    let lines = basket_only["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{basket_only:?}");
    assert_eq!(lines[0]["source_order_leistung_id"], hours.to_string());

    let billing_invoices = format!("/api/v1/patients/{}/billing-invoices", case.patient_id);
    let (status, interim) = call(
        &case.ctx.app,
        "POST",
        &billing_invoices,
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": basket_only["id"],
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": 3 }],
            "external_invoice_ids": [],
            "order_services": [],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{interim:?}");

    sqlx::query(
        r#"INSERT INTO order_leistungen (
               order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
               agency_service_id
           ) VALUES ($1, $2, 'Organisation der Behandlung', 1, 300, 'EUR', 19, $3)"#,
    )
    .bind(case.order_id)
    .bind(case.patient_id)
    .bind(case.treatment_organization)
    .execute(&case.ctx.pool)
    .await
    .unwrap();
    let (status, next) = call(
        &case.ctx.app,
        "POST",
        &quotes,
        &case.ceo,
        Some(json!({ "notes": "Mit Planung" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{next:?}");
    assert!(
        !next["line_items"].to_string().contains(&hours.to_string()),
        "{next:?}"
    );

    let basket = case.basket(&case.billing).await;
    assert_eq!(item(&basket, hours)["on_invoice"], true, "{basket:?}");
    let next_id = next["id"].as_str().unwrap();
    let (status, quote) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/quotes/{next_id}"),
        &case.billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{quote:?}");
    assert!(
        !quote["delivered_services_outside_quote"]
            .to_string()
            .contains(&hours.to_string()),
        "{quote:?}"
    );
    let (status, refused) = call(
        &case.ctx.app,
        "POST",
        &billing_invoices,
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": next_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [{ "order_leistung_id": hours, "quantity": 3 }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused:?}");
    assert_eq!(refused["error"], "final_order_service_not_billable");
}

impl Case {
    async fn cancel_service(&self, line: Uuid, reason: &str) -> (StatusCode, Value) {
        call(
            &self.ctx.app,
            "POST",
            &format!("/api/v1/orders/{}/leistungen/{line}/cancel", self.order_id),
            &self.ceo,
            Some(json!({ "reason": reason })),
        )
        .await
    }
}

#[tokio::test]
async fn cancelling_a_split_report_line_cancels_its_open_rest() {
    let Some(case) = case().await else {
        return;
    };
    let (_, line) = case.reported_line(5.0, 1).await;
    let (status, split) = case
        .split(line, json!({ "quantity": "4", "remainder": "open" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{split:?}");
    let rest = Uuid::parse_str(split["remainder_id"].as_str().unwrap()).unwrap();

    let (status, body) = case.cancel_service(line, "Bericht storniert").await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body["cancelled_split_rests"], json!([rest]));
    let (rest_status, rest_reason): (String, Option<String>) =
        sqlx::query_as("SELECT status, cancellation_reason FROM order_leistungen WHERE id = $1")
            .bind(rest)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(rest_status, "cancelled");
    assert_eq!(rest_reason.as_deref(), Some("Bericht storniert"));

    let (_, replacement) = case.reported_line(5.0, 2).await;
    gmed_server::routes::appointments::run_interpreter_report_billing_sync_once(&case.ctx.state)
        .await
        .unwrap();
    let lines: Vec<(Uuid, Decimal)> = sqlx::query_as(
        r#"SELECT id, quantity FROM order_leistungen
           WHERE order_id = $1 AND status <> 'cancelled' ORDER BY created_at, id"#,
    )
    .bind(case.order_id)
    .fetch_all(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(lines, vec![(replacement, dec("5"))]);
}

#[tokio::test]
async fn a_split_report_line_is_not_cancelled_over_its_billed_rest() {
    let Some(case) = case().await else {
        return;
    };
    let (_, line) = case.reported_line(5.0, 1).await;
    let (status, split) = case
        .split(line, json!({ "quantity": "4", "remainder": "open" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{split:?}");
    let rest = Uuid::parse_str(split["remainder_id"].as_str().unwrap()).unwrap();
    let (status, created) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [{ "order_leistung_id": rest, "quantity": "1" }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");

    let (status, preview) = call(
        &case.ctx.app,
        "GET",
        &format!(
            "/api/v1/orders/{}/leistungen/{line}/cancellation-preview",
            case.order_id
        ),
        &case.ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview:?}");
    assert_eq!(preview["blocked_reason"], "order_service_split_rest_billed");

    let (status, body) = case.cancel_service(line, "Bericht storniert").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body:?}");
    assert_eq!(body["code"], "order_service_split_rest_billed");
    assert_eq!(body["billed_split_rest_ids"], json!([rest]));
    let statuses: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM order_leistungen WHERE id = ANY($1) ORDER BY created_at, id",
    )
    .bind(vec![line, rest])
    .fetch_all(&case.ctx.pool)
    .await
    .unwrap();
    assert!(
        statuses.iter().all(|status| status != "cancelled"),
        "{statuses:?}"
    );
}

#[tokio::test]
async fn removing_a_split_basket_item_leaves_its_rest() {
    let Some(case) = case().await else {
        return;
    };
    let item_id = case
        .add_ok(
            &case.billing,
            json!({
                "kind": "service",
                "agency_service_id": case.treatment_organization,
                "quantity": 5,
                "service_date": days_ago(1),
            }),
        )
        .await;
    let (status, split) = case
        .split(item_id, json!({ "quantity": "4", "remainder": "open" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{split:?}");
    let rest = Uuid::parse_str(split["remainder_id"].as_str().unwrap()).unwrap();
    let (status, body) = case.delete(&case.billing, item_id).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let basket = case.basket(&case.billing).await;
    assert!(!has_item(&basket, item_id));
    assert_eq!(money(&item(&basket, rest)["quantity"]), dec("1"));
}

#[tokio::test]
async fn the_rest_of_an_estimate_line_billed_in_part_stays_open_in_the_basket() {
    let Some(case) = case().await else {
        return;
    };
    sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'approved', delivered_at = now(), approved_at = now()
           WHERE id = $1"#,
    )
    .bind(case.planned_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();
    let whole_gross = money(&item(&case.basket(&case.billing).await, case.planned_id)["gross"]);
    let interim = |quantity: u32| {
        json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": quantity }],
            "external_invoice_ids": [],
        })
    };
    let path = format!("/api/v1/patients/{}/billing-invoices", case.patient_id);
    let (status, created) = call(
        &case.ctx.app,
        "POST",
        &path,
        &case.billing,
        Some(interim(1)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");

    let basket = case.basket(&case.billing).await;
    let line = item(&basket, case.planned_id);
    assert_eq!(line["on_invoice"], true, "{line:?}");
    assert_eq!(line["editable"], false, "{line:?}");
    assert_eq!(money(&line["billed_quantity"]), dec("1"), "{line:?}");
    assert_eq!(money(&line["open_quantity"]), dec("3"), "{line:?}");
    let open_gross = money(&line["open_gross"]);
    assert_eq!(open_gross * dec("4"), whole_gross * dec("3"), "{line:?}");
    let queue_path = format!(
        "/api/v1/basket-billing-queue?patient_id={}",
        case.patient_id
    );
    let (status, queue) = call(&case.ctx.app, "GET", &queue_path, &case.billing, None).await;
    assert_eq!(status, StatusCode::OK, "{queue:?}");
    let rows = queue["items"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{queue:?}");
    assert_eq!(rows[0]["open_items"], 1, "{queue:?}");
    assert_eq!(money(&rows[0]["total_gross"]), open_gross, "{queue:?}");

    let (status, refused) = call(
        &case.ctx.app,
        "POST",
        &path,
        &case.billing,
        Some(interim(4)),
    )
    .await;
    assert!(status.is_client_error(), "{status} {refused:?}");
    let (status, created) = call(
        &case.ctx.app,
        "POST",
        &path,
        &case.billing,
        Some(interim(3)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let basket = case.basket(&case.billing).await;
    let line = item(&basket, case.planned_id);
    assert_eq!(line["on_invoice"], true, "{line:?}");
    assert_eq!(money(&line["open_quantity"]), dec("0"), "{line:?}");
    let (_, queue) = call(&case.ctx.app, "GET", &queue_path, &case.billing, None).await;
    assert_eq!(queue["items"].as_array().unwrap().len(), 0, "{queue:?}");
}

#[tokio::test]
async fn a_kostenuebernahme_keeps_the_supplier_number_and_date_of_the_paid_invoice() {
    let Some(case) = case().await else {
        return;
    };
    let outlay = json!({
        "kind": "kostenuebernahme",
        "description": "Radiologie Mitte, Nr. R-2026-17",
        "amount_gross": "80,00",
        "paid_on": days_ago(1),
        "outlay_kind": "subcontractor",
        "supplier_name": "Radiologie Mitte",
        "external_invoice_number": "R-2026-17",
        "invoice_date": days_ago(9),
    });
    let mut future = outlay.clone();
    future["invoice_date"] = json!(days_ahead(1));
    let (status, body) = case.add(&case.billing, future).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");

    let outlay_id = case.add_ok(&case.billing, outlay).await;
    let supplier: (String, String, Option<chrono::NaiveDate>) = sqlx::query_as(
        r#"SELECT supplier_name, external_invoice_number, invoice_date
           FROM external_invoices WHERE order_leistung_id = $1"#,
    )
    .bind(outlay_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(supplier.0, "Radiologie Mitte");
    assert_eq!(supplier.1, "R-2026-17");
    assert_eq!(
        supplier.2,
        Some(today() - chrono::Duration::days(9)),
        "the invoice date, not the payment day"
    );
    let basket = case.basket(&case.billing).await;
    assert_eq!(item(&basket, outlay_id)["service_date"], days_ago(1));
}

#[tokio::test]
async fn a_completed_order_is_still_billed_from_its_basket() {
    let Some(case) = case().await else {
        return;
    };
    let hours = case
        .add_ok(
            &case.billing,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 3, "service_date": days_ago(2) }),
        )
        .await;
    sqlx::query("UPDATE orders SET status = 'completed' WHERE id = $1")
        .bind(case.order_id)
        .execute(&case.ctx.pool)
        .await
        .unwrap();

    let queue_path = format!(
        "/api/v1/basket-billing-queue?patient_id={}",
        case.patient_id
    );
    let (_, queue) = call(&case.ctx.app, "GET", &queue_path, &case.billing, None).await;
    assert_eq!(queue["items"].as_array().unwrap().len(), 1, "{queue:?}");

    let (status, late_body) = case
        .add(
            &case.billing,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 1, "service_date": days_ago(1) }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{late_body:?}");
    let late_id = Uuid::parse_str(late_body["id"].as_str().unwrap()).unwrap();
    let (status, body) = case
        .patch(&case.billing, late_id, json!({ "quantity": 2 }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let (status, body) = case.delete(&case.billing, late_id).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");

    let (status, body) = case
        .patch(
            &case.billing,
            hours,
            json!({ "invoice_note": "Begleitung zur Entlassung" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let (status, split) = case
        .split(
            hours,
            json!({ "quantity": "2", "remainder": "not_billable",
                    "not_billable_reason": "Kulanz" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{split:?}");
    let (status, created) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [{ "order_leistung_id": hours, "quantity": "2" }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let (_, queue) = call(&case.ctx.app, "GET", &queue_path, &case.billing, None).await;
    assert_eq!(queue["items"].as_array().unwrap().len(), 0, "{queue:?}");
}

#[tokio::test]
async fn billing_makes_the_missing_estimate_of_a_basket_only_order_and_bills_it() {
    let Some(case) = case().await else {
        return;
    };
    sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2,
               cancellation_reason = 'Testfall'
           WHERE id = $1"#,
    )
    .bind(case.planned_id)
    .bind(case.ctx.admin_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE quotes SET status = 'rejected' WHERE order_id = $1")
        .bind(case.order_id)
        .execute(&case.ctx.pool)
        .await
        .unwrap();
    let hours = case
        .add_ok(
            &case.billing,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 2, "service_date": days_ago(1) }),
        )
        .await;

    let (status, quote) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/orders/{}/quotes", case.order_id),
        &case.billing,
        Some(json!({})),
    )
    .await;
    assert!(status.is_success(), "{status} {quote:?}");
    let lines = quote["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{quote:?}");
    assert_eq!(
        lines[0]["source_order_leistung_id"],
        hours.to_string(),
        "{quote:?}"
    );
    let (status, created) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": quote["id"],
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": 2 }],
            "external_invoice_ids": [],
            "order_services": [],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let basket = case.basket(&case.billing).await;
    assert_eq!(item(&basket, hours)["on_invoice"], true);
}

#[tokio::test]
async fn work_recorded_as_not_billed_is_no_open_money() {
    let Some(case) = case().await else {
        return;
    };
    let budget_path = format!("/api/v1/orders/{}/budget", case.order_id);
    let (status, before) = call(&case.ctx.app, "GET", &budget_path, &case.ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{before:?}");
    let waived = case
        .add_ok(
            &case.billing,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 3, "service_date": days_ago(1),
                    "patient_billable": false, "not_billable_reason": "Kulanz" }),
        )
        .await;
    let (status, after) = call(&case.ctx.app, "GET", &budget_path, &case.ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{after:?}");
    assert_eq!(
        money(&after["planned_own_services_gross"]),
        money(&before["planned_own_services_gross"]),
        "{after:?}"
    );

    let (status, order) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/orders/{}", case.order_id),
        &case.ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order:?}");
    let service = order["leistungen"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["id"] == waived.to_string())
        .unwrap_or_else(|| panic!("the waived service is listed: {order:?}"));
    assert_eq!(service["billing_status"], "not_billable", "{service:?}");
    assert_eq!(service["patient_billable"], false, "{service:?}");
    assert_eq!(service["not_billable_reason"], "Kulanz", "{service:?}");

    let (status, statement) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/patients/{}/account-statement", case.patient_id),
        &case.ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{statement:?}");
    let row = statement["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == waived.to_string())
        .unwrap_or_else(|| panic!("the waived service is on the statement: {statement:?}"));
    assert_eq!(row["payment_state"], "not_billable", "{row:?}");
}

#[tokio::test]
async fn basket_actuals_do_not_inflate_estimate_total_and_are_flagged_on_order() {
    let Some(case) = case().await else {
        return;
    };

    let planned_total: Decimal = sqlx::query_scalar("SELECT order_service_total_gross($1)")
        .bind(case.order_id)
        .fetch_one(&case.ctx.pool)
        .await
        .unwrap();
    assert!(planned_total > Decimal::ZERO);

    let basket_line = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "service",
                "agency_service_id": case.treatment_organization,
                "quantity": 2,
                "service_date": days_ago(1),
            }),
        )
        .await;

    let total_after: Decimal = sqlx::query_scalar("SELECT order_service_total_gross($1)")
        .bind(case.order_id)
        .fetch_one(&case.ctx.pool)
        .await
        .unwrap();
    assert_eq!(
        total_after, planned_total,
        "basket actuals must not inflate order_service_total_gross when planned services exist"
    );

    let (status, order) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/orders/{}", case.order_id),
        &case.ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order:?}");
    assert_eq!(money(&order["total_estimated"]), planned_total, "{order:?}");

    let lines = order["leistungen"].as_array().unwrap();
    let planned_row = lines
        .iter()
        .find(|line| line["id"] == case.planned_id.to_string())
        .expect("planned line present");
    assert_eq!(planned_row["basket_item"], false, "{planned_row:?}");
    assert!(planned_row["basket_added_at"].is_null(), "{planned_row:?}");

    let basket_row = lines
        .iter()
        .find(|line| line["id"] == basket_line.to_string())
        .expect("basket line present for supplier invoice lookups");
    assert_eq!(basket_row["basket_item"], true, "{basket_row:?}");
    assert!(
        basket_row["basket_added_at"].as_str().is_some(),
        "{basket_row:?}"
    );
}

#[tokio::test]
async fn a_released_final_invoice_counts_the_billed_basket_in_the_order_sum() {
    let Some(case) = case().await else {
        return;
    };
    sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'approved', delivered_at = now(), approved_at = now()
           WHERE id = $1"#,
    )
    .bind(case.planned_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();
    let (pool, order_id) = (&case.ctx.pool, case.order_id);
    let total = || async move {
        sqlx::query_as::<_, (Decimal, Decimal)>(
            "SELECT order_service_total_gross(id), total_estimated FROM orders WHERE id = $1",
        )
        .bind(order_id)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let (planned_total, _) = total().await;
    let organisation = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "service",
                "agency_service_id": case.treatment_organization,
                "quantity": 1,
                "service_date": days_ago(1),
            }),
        )
        .await;
    let organisation_gross = money(&item(&case.basket(&case.billing).await, organisation)["gross"]);
    assert!(organisation_gross > Decimal::ZERO);
    assert_eq!(total().await.0, planned_total);

    let (status, invoice) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "final",
            "line_items": [{ "line_index": 0, "quantity": 4 }],
            "external_invoice_ids": [],
            "order_services": [{ "order_leistung_id": organisation, "quantity": 1 }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice:?}");
    let invoice_id = invoice["id"].as_str().unwrap().to_string();
    assert_eq!(total().await.0, planned_total);
    let status_path = format!("/api/v1/invoices/{invoice_id}/status");
    let (status, released) = call(
        &case.ctx.app,
        "POST",
        &status_path,
        &case.ceo,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released:?}");
    let settled = planned_total + organisation_gross;
    assert_eq!(total().await, (settled, settled));
    let (status, order) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/orders/{}", case.order_id),
        &case.ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order:?}");
    assert_eq!(money(&order["total_estimated"]), settled, "{order:?}");

    let (status, cancelled) = call(
        &case.ctx.app,
        "POST",
        &status_path,
        &case.ceo,
        Some(json!({ "status": "cancelled", "reason": "Neu ausstellen" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled:?}");
    assert_eq!(total().await, (planned_total, planned_total));
}

#[tokio::test]
async fn line_terms_refuse_a_quantity_and_skip_an_unchanged_save() {
    let Some(case) = case().await else {
        return;
    };
    let (pool, order_id) = (&case.ctx.pool, case.order_id);
    let audits = || async move {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM audit_log WHERE entity_id = $1")
            .bind(order_id)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    let terms = format!(
        "/api/v1/orders/{}/leistungen/{}/terms",
        case.order_id, case.planned_id
    );
    let before = audits().await;
    let (status, refused) = call(
        &case.ctx.app,
        "POST",
        &terms,
        &case.ceo,
        Some(json!({ "discount_percent": 0, "quantity": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused:?}");
    let quantity: Decimal =
        sqlx::query_scalar("SELECT quantity FROM order_leistungen WHERE id = $1")
            .bind(case.planned_id)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(quantity, dec("4"));
    assert_eq!(audits().await, before);

    case.sign().await;
    let (status, same) = call(
        &case.ctx.app,
        "POST",
        &terms,
        &case.ceo,
        Some(json!({ "discount_percent": 0, "confirm_signature_reset": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{same:?}");
    assert_eq!(same["signature_reset"], false);
    assert_eq!(audits().await, before);
    assert!(case.signed().await);

    let (status, changed) = call(
        &case.ctx.app,
        "POST",
        &terms,
        &case.ceo,
        Some(json!({ "discount_percent": 10, "confirm_signature_reset": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed:?}");
    assert!(audits().await > before);
}

#[tokio::test]
async fn decoupled_patient_billing_multi_order_late_outlay_and_orderless_invoice() {
    let Some(case) = case().await else {
        return;
    };

    sqlx::query(
        "UPDATE order_leistungen SET status = 'delivered', delivered_at = now() WHERE id = $1",
    )
    .bind(case.planned_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();
    let order1_service = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "service",
                "agency_service_id": case.treatment_organization,
                "quantity": 1,
                "service_date": days_ago(5),
                "invoice_note": "Organisation Aufenthalt 1",
            }),
        )
        .await;
    sqlx::query(
        r#"INSERT INTO order_followup_flows (
               order_id, doctor_followup_status, followup_1w_status, followup_1m_status,
               followup_6m_status, package_end_status, results_handoff_status
           ) VALUES ($1, 'not_required', 'not_required', 'not_required',
                     'not_required', 'not_required', 'completed')
           ON CONFLICT (order_id) DO UPDATE SET
               doctor_followup_status = 'not_required',
               followup_1w_status = 'not_required',
               followup_1m_status = 'not_required',
               followup_6m_status = 'not_required',
               package_end_status = 'not_required',
               results_handoff_status = 'completed'"#,
    )
    .bind(case.order_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();

    sqlx::query("UPDATE orders SET status = 'completed', phase = 'followup' WHERE id = $1")
        .bind(case.order_id)
        .execute(&case.ctx.pool)
        .await
        .unwrap();

    let (status, pipeline) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/orders/{}/pipeline", case.order_id),
        &case.manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{pipeline:?}");
    let closure_stage = pipeline["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == "closure")
        .unwrap();
    assert_eq!(closure_stage["state"], "done", "{pipeline:?}");

    let late_outlay = case
        .add_ok(
            &case.billing,
            json!({
                "kind": "kostenuebernahme",
                "description": "Labor Berlin Rechnung 42",
                "amount_gross": "340.50",
                "paid_on": days_ago(1),
                "outlay_kind": "patient_invoice",
                "invoice_note": "Nachzügler Laborrechnung",
            }),
        )
        .await;

    let order2_number = format!("AUF-C2-{}", Uuid::new_v4().simple());
    let order2_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (patient_id, order_number, status, phase, currency, created_by)
           VALUES ($1, $2, 'active', 'execution', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(case.patient_id)
    .bind(&order2_number)
    .bind(case.ctx.admin_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    let (status, order2_basket_res) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/orders/{order2_id}/basket"),
        &case.manager,
        Some(json!({
            "kind": "service",
            "agency_service_id": case.interpreter_hours,
            "quantity": 2,
            "service_date": days_ago(2),
            "invoice_note": "Begleitung Zweitauftrag",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{order2_basket_res:?}");
    let order2_service = Uuid::parse_str(order2_basket_res["id"].as_str().unwrap()).unwrap();

    let concierge_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO concierge_services (
               patient_id, order_id, service_kind, title, status, billing_status,
               currency, quantity, unit_price, starts_at, completed_at, created_by
           ) VALUES (
               $1, $2, 'transfer', 'Flughafentransfer Auftrag 2', 'completed', 'ready',
               'EUR', 1, 120.00, now(), now(), $3
           ) RETURNING id"#,
    )
    .bind(case.patient_id)
    .bind(order2_id)
    .bind(case.ctx.admin_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();

    let order1_number: String = sqlx::query_scalar("SELECT order_number FROM orders WHERE id = $1")
        .bind(case.order_id)
        .fetch_one(&case.ctx.pool)
        .await
        .unwrap();

    let ws_path = format!("/api/v1/patients/{}/billing-workspace", case.patient_id);
    let (status, ws) = call(&case.ctx.app, "GET", &ws_path, &case.billing, None).await;
    assert_eq!(status, StatusCode::OK, "{ws:?}");
    let open_services = ws["open_services"].as_array().unwrap();
    let find_open = |id: Uuid| {
        open_services
            .iter()
            .find(|item| item["id"] == id.to_string())
            .unwrap_or_else(|| panic!("expected {id} in open_services: {open_services:?}"))
    };
    assert_eq!(find_open(order1_service)["order_status"], "completed");
    assert_eq!(find_open(late_outlay)["is_cost_passthrough"], true);
    assert_eq!(find_open(late_outlay)["outlay_kind"], "patient_invoice");
    assert_eq!(money(&find_open(late_outlay)["open_gross"]), dec("340.50"));
    assert_eq!(find_open(order2_service)["order_number"], order2_number);

    let billing_path = format!("/api/v1/patients/{}/billing-invoices", case.patient_id);
    let (status, created) = call(
        &case.ctx.app,
        "POST",
        &billing_path,
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": null,
            "quote_id": null,
            "currency": "EUR",
            "invoice_type": "final",
            "external_invoice_ids": [],
            "concierge_service_ids": [concierge_id],
            "order_services": [
                { "order_leistung_id": order1_service, "quantity": "1" },
                { "order_leistung_id": late_outlay, "quantity": "1" },
                { "order_leistung_id": order2_service, "quantity": "2" },
            ],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let invoice_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    assert!(created["order_id"].is_null(), "{created:?}");
    assert!(created["quote_id"].is_null(), "{created:?}");
    let lines = created["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert_eq!(lines[0]["source"], "final_order_service");
    assert_eq!(lines[0]["source_order_id"], case.order_id.to_string());
    assert_eq!(lines[1]["source_order_id"], case.order_id.to_string());
    assert_eq!(lines[2]["source_order_id"], order2_id.to_string());
    assert_eq!(lines[3]["source"], "concierge_service");

    let order3_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (patient_id, order_number, status, phase, currency, created_by)
           VALUES ($1, $2, 'active', 'execution', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(case.patient_id)
    .bind(format!("AUF-C3-{}", Uuid::new_v4().simple()))
    .bind(case.ctx.admin_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    for (order, order_lines, expected) in [
        (case.order_id, true, true),
        (order2_id, true, true),
        (order3_id, true, false),
        (case.order_id, false, false),
    ] {
        let path =
            format!("/api/v1/invoices?order_id={order}&order_lines={order_lines}&per_page=100");
        let (status, list) = call(&case.ctx.app, "GET", &path, &case.billing, None).await;
        assert_eq!(status, StatusCode::OK, "{list:?}");
        let listed = list["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == invoice_id.to_string());
        assert_eq!(
            listed, expected,
            "{order} order_lines={order_lines}: {list:?}"
        );
    }

    let (status, conflict) = call(
        &case.ctx.app,
        "POST",
        &billing_path,
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": null,
            "quote_id": null,
            "currency": "EUR",
            "invoice_type": "interim",
            "external_invoice_ids": [],
            "order_services": [{ "order_leistung_id": late_outlay, "quantity": "1" }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict:?}");
    assert_eq!(conflict["error"], "final_order_service_not_billable");

    let (_, ws_after) = call(&case.ctx.app, "GET", &ws_path, &case.billing, None).await;
    let remaining_ids: Vec<&str> = ws_after["open_services"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert!(!remaining_ids.contains(&order1_service.to_string().as_str()));
    assert!(!remaining_ids.contains(&late_outlay.to_string().as_str()));
    assert!(!remaining_ids.contains(&order2_service.to_string().as_str()));

    let (status, released) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &case.billing,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released:?}");
    for svc_id in [order1_service, late_outlay, order2_service] {
        let st: String = sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = $1")
            .bind(svc_id)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
        assert_eq!(st, "invoiced", "service {svc_id} should be invoiced");
    }

    let invoice_total = money(&created["total_gross"]);
    let billed_for = |order: Uuid| -> Decimal {
        lines
            .iter()
            .filter(|line| line["source_order_id"] == order.to_string())
            .map(|line| money(&line["line_gross"]))
            .sum()
    };
    assert_eq!(lines[3]["source_order_id"], order2_id.to_string());
    assert_eq!(
        billed_for(case.order_id) + billed_for(order2_id),
        invoice_total
    );
    let mut recognized = Decimal::ZERO;
    let mut outstanding = Decimal::ZERO;
    for (oid, expected_svc) in [(case.order_id, order1_service), (order2_id, order2_service)] {
        let (status, econ) = call(
            &case.ctx.app,
            "GET",
            &format!("/api/v1/orders/{oid}/economics"),
            &case.ceo,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{econ:?}");
        let row = econ["services"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["order_leistung_id"] == expected_svc.to_string())
            .unwrap_or_else(|| panic!("expected service {expected_svc} in economics: {econ:?}"));
        assert!(
            money(&row["actual_revenue_gross"]) > Decimal::ZERO,
            "expected attributed revenue for {expected_svc}: {row:?}"
        );
        let actual = &econ["actual"];
        assert_eq!(
            money(&actual["recognized_revenue_gross"]),
            billed_for(oid),
            "{econ:?}"
        );
        assert_eq!(
            money(&actual["invoice_outstanding_gross"]),
            billed_for(oid),
            "{econ:?}"
        );
        assert_eq!(
            money(&actual["patient_cash_collected_gross"]),
            Decimal::ZERO
        );
        assert!(
            !econ["warnings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|warning| warning == "unassigned_invoice_revenue"),
            "{econ:?}"
        );
        recognized += money(&actual["recognized_revenue_gross"]);
        outstanding += money(&actual["invoice_outstanding_gross"]);
    }
    assert_eq!(recognized, invoice_total);
    assert_eq!(outstanding, invoice_total);
    let (_, econ2) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/orders/{order2_id}/economics"),
        &case.ceo,
        None,
    )
    .await;
    let concierge_sale = econ2["concierge_sales"]["services"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == concierge_id.to_string())
        .unwrap_or_else(|| panic!("concierge service in economics: {econ2:?}"));
    assert_eq!(concierge_sale["invoiced"], true, "{concierge_sale:?}");
    assert_eq!(
        money(&concierge_sale["invoiced_gross"]),
        money(&lines[3]["line_gross"]),
        "{concierge_sale:?}"
    );

    let pdf_req = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/invoices/{invoice_id}/pdf"))
        .header("Authorization", &case.billing)
        .body(Body::empty())
        .unwrap();
    let pdf_res = case.ctx.app.clone().oneshot(pdf_req).await.unwrap();
    assert_eq!(pdf_res.status(), StatusCode::OK);
    let pdf_bytes = axum::body::to_bytes(pdf_res.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-"));
    let pdf_doc = lopdf::Document::load_mem(&pdf_bytes).expect("valid invoice PDF");
    let pages: Vec<u32> = pdf_doc.get_pages().keys().copied().collect();
    let pdf_text = pdf_doc.extract_text(&pages).unwrap_or_default();
    assert!(
        !pdf_text.contains(&order1_number),
        "orderless invoice PDF must omit Order 1 number {order1_number}"
    );
    assert!(
        !pdf_text.contains(&order2_number),
        "orderless invoice PDF must omit Order 2 number {order2_number}"
    );

    let (status, cancelled) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &case.billing,
        Some(json!({ "status": "cancelled", "reason": "Stornierung Sammelrechnung" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled:?}");
    for svc_id in [order1_service, late_outlay, order2_service] {
        let st: String = sqlx::query_scalar("SELECT status FROM order_leistungen WHERE id = $1")
            .bind(svc_id)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
        assert_eq!(
            st, "delivered",
            "service {svc_id} should revert to delivered"
        );
    }
    let (_, ws_reopened) = call(&case.ctx.app, "GET", &ws_path, &case.billing, None).await;
    let reopened_ids: Vec<&str> = ws_reopened["open_services"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert!(reopened_ids.contains(&order1_service.to_string().as_str()));
    assert!(reopened_ids.contains(&late_outlay.to_string().as_str()));
    assert!(reopened_ids.contains(&order2_service.to_string().as_str()));

    for oid in [case.order_id, order2_id] {
        let (_, econ) = call(
            &case.ctx.app,
            "GET",
            &format!("/api/v1/orders/{oid}/economics"),
            &case.ceo,
            None,
        )
        .await;
        assert_eq!(
            money(&econ["actual"]["recognized_revenue_gross"]),
            Decimal::ZERO,
            "{econ:?}"
        );
    }

    let (status, again) = call(
        &case.ctx.app,
        "POST",
        &billing_path,
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": null,
            "quote_id": null,
            "currency": "EUR",
            "invoice_type": "interim",
            "external_invoice_ids": [],
            "order_services": [
                { "order_leistung_id": order1_service, "quantity": "1" },
                { "order_leistung_id": late_outlay, "quantity": "1" },
                { "order_leistung_id": order2_service, "quantity": "2" },
            ],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{again:?}");
    let again_id = Uuid::parse_str(again["id"].as_str().unwrap()).unwrap();
    let again_total = money(&again["total_gross"]);
    let again_lines = again["line_items"].as_array().unwrap();
    let again_billed_for = |order: Uuid| -> Decimal {
        again_lines
            .iter()
            .filter(|line| line["source_order_id"] == order.to_string())
            .map(|line| money(&line["line_gross"]))
            .sum()
    };
    let (status, released) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/invoices/{again_id}/status"),
        &case.billing,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released:?}");
    let paid = dec("100.00");
    let (status, payment) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/invoices/{again_id}/payments"),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": "100.00",
            "payment_method": "bank_transfer",
            "received_on": days_ago(0),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{payment:?}");
    let mut collected = Decimal::ZERO;
    let mut outstanding = Decimal::ZERO;
    for oid in [case.order_id, order2_id] {
        let (status, econ) = call(
            &case.ctx.app,
            "GET",
            &format!("/api/v1/orders/{oid}/economics"),
            &case.ceo,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{econ:?}");
        let actual = &econ["actual"];
        let billed = again_billed_for(oid);
        assert_eq!(
            money(&actual["recognized_revenue_gross"]),
            billed,
            "{econ:?}"
        );
        let order_collected = money(&actual["patient_cash_collected_gross"]);
        let expected_collected = gmed_server::money::round_cents(paid * billed / again_total);
        assert!(
            (order_collected - expected_collected).abs() <= dec("0.01"),
            "{order_collected} vs {expected_collected}: {econ:?}"
        );
        assert_eq!(
            money(&actual["invoice_settled_gross"]),
            order_collected,
            "{econ:?}"
        );
        assert_eq!(
            money(&actual["invoice_outstanding_gross"]),
            billed - order_collected,
            "{econ:?}"
        );
        collected += order_collected;
        outstanding += money(&actual["invoice_outstanding_gross"]);
    }
    assert!((collected - paid).abs() <= dec("0.01"), "{collected}");
    assert!(
        (outstanding - (again_total - paid)).abs() <= dec("0.01"),
        "{outstanding}"
    );
}

async fn document_source(case: &Case, document_id: Uuid) -> (Option<Uuid>, Option<String>) {
    sqlx::query_as("SELECT source_provider_id, source_institution FROM documents WHERE id = $1")
        .bind(document_id)
        .fetch_one(&case.ctx.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_source_named_on_the_document_by_hand_survives_the_outlay_provider() {
    let Some(case) = case().await else {
        return;
    };
    let pharmacy_id: Uuid = sqlx::query_scalar(
        "INSERT INTO providers (name, provider_type) VALUES ('Linden-Apotheke', 'non_medical') RETURNING id",
    )
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    let original = case.seed_document("Apothekenrechnung").await;
    sqlx::query("UPDATE documents SET source_institution = 'Abrechnungszentrum' WHERE id = $1")
        .bind(original)
        .execute(&case.ctx.pool)
        .await
        .unwrap();
    let (status, created) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/orders/{}/basket", case.order_id),
        &case.manager,
        Some(json!({
            "kind": "kostenuebernahme",
            "description": "Linden-Apotheke, Rezept 7",
            "amount_gross": "12.00",
            "outlay_kind": "patient_invoice",
            "document_id": original,
            "provider_id": pharmacy_id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    assert_eq!(
        document_source(&case, original).await,
        (None, Some("Abrechnungszentrum".into()))
    );
}

#[tokio::test]
async fn outlay_with_system_provider_links_external_invoice_and_allows_updating_provider() {
    let Some(case) = case().await else {
        return;
    };
    let pharmacy_id: Uuid = sqlx::query_scalar(
        "INSERT INTO providers (name, provider_type) VALUES ('Wittelsbacher-Apotheke', 'non_medical') RETURNING id",
    )
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    let other_provider_id: Uuid = sqlx::query_scalar(
        "INSERT INTO providers (name, provider_type) VALUES ('Sonnen-Apotheke', 'non_medical') RETURNING id",
    )
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();

    let (status, bad) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/orders/{}/basket", case.order_id),
        &case.manager,
        Some(json!({
            "kind": "kostenuebernahme",
            "description": "Apotheke Rezept 123",
            "amount_gross": "48.50",
            "outlay_kind": "patient_invoice",
            "provider_id": Uuid::new_v4(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad:?}");

    let original = case.seed_document("Apothekenrechnung").await;
    let (status, created) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/orders/{}/basket", case.order_id),
        &case.manager,
        Some(json!({
            "kind": "kostenuebernahme",
            "description": "Wittelsbacher-Apotheke, Rezept 123",
            "amount_gross": "48.50",
            "outlay_kind": "patient_invoice",
            "document_id": original,
            "provider_id": pharmacy_id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let line_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let external_invoice_id: Uuid = created["external_invoice_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let (ext_provider, ext_supplier): (Option<Uuid>, Option<String>) =
        sqlx::query_as("SELECT provider_id, supplier_name FROM external_invoices WHERE id = $1")
            .bind(external_invoice_id)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(ext_provider, Some(pharmacy_id));
    assert_eq!(ext_supplier.as_deref(), Some("Wittelsbacher-Apotheke"));
    assert_eq!(
        document_source(&case, original).await,
        (Some(pharmacy_id), Some("Wittelsbacher-Apotheke".into()))
    );

    let basket = case.basket(&case.manager).await;
    let basket_item = item(&basket, line_id);
    assert_eq!(basket_item["provider_id"], json!(pharmacy_id));
    assert_eq!(basket_item["provider_name"], "Wittelsbacher-Apotheke");

    let archived_provider_id: Uuid = sqlx::query_scalar(
        "INSERT INTO providers (name, provider_type, is_active, archived_at) VALUES ('Alte Apotheke', 'non_medical', false, now()) RETURNING id",
    )
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    let (status, refused) = call(
        &case.ctx.app,
        "PATCH",
        &format!("/api/v1/orders/{}/basket/{}", case.order_id, line_id),
        &case.manager,
        Some(json!({ "provider_id": archived_provider_id })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused:?}");

    let (status, updated) = call(
        &case.ctx.app,
        "PATCH",
        &format!("/api/v1/orders/{}/basket/{}", case.order_id, line_id),
        &case.manager,
        Some(json!({ "provider_id": other_provider_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated:?}");
    let (ext_provider_after, ext_supplier_after): (Option<Uuid>, Option<String>) =
        sqlx::query_as("SELECT provider_id, supplier_name FROM external_invoices WHERE id = $1")
            .bind(external_invoice_id)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(ext_provider_after, Some(other_provider_id));
    assert_eq!(ext_supplier_after.as_deref(), Some("Sonnen-Apotheke"));
    assert_eq!(
        document_source(&case, original).await,
        (Some(other_provider_id), Some("Sonnen-Apotheke".into()))
    );
    let switches: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM audit_log
           WHERE action = 'update_order_basket_item' AND entity_id = $1
             AND context -> 'previous' ->> 'provider_id' = $2
             AND context ->> 'provider_id' = $3"#,
    )
    .bind(line_id)
    .bind(pharmacy_id.to_string())
    .bind(other_provider_id.to_string())
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(switches, 1);

    let (status, unlinked) = call(
        &case.ctx.app,
        "PATCH",
        &format!("/api/v1/orders/{}/basket/{}", case.order_id, line_id),
        &case.manager,
        Some(json!({ "provider_id": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unlinked:?}");
    let (ext_provider_unlinked, ext_supplier_unlinked): (Option<Uuid>, Option<String>) =
        sqlx::query_as("SELECT provider_id, supplier_name FROM external_invoices WHERE id = $1")
            .bind(external_invoice_id)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap();
    assert_eq!(ext_provider_unlinked, None);
    assert_eq!(document_source(&case, original).await, (None, None));
    assert_eq!(
        ext_supplier_unlinked.as_deref(),
        Some("Wittelsbacher-Apotheke, Rezept 123")
    );
    let (status, supplier_invoices) = call(
        &case.ctx.app,
        "GET",
        &format!("/api/v1/orders/{}/external-invoices", case.order_id),
        &case.manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{supplier_invoices:?}");
    let listed = supplier_invoices
        .as_array()
        .unwrap()
        .iter()
        .find(|invoice| invoice["id"] == external_invoice_id.to_string())
        .unwrap_or_else(|| panic!("supplier invoice listed: {supplier_invoices:?}"));
    assert!(listed["provider_id"].is_null(), "{listed:?}");
    assert_eq!(
        listed["provider_name"], "Wittelsbacher-Apotheke, Rezept 123",
        "{listed:?}"
    );
    let basket = case.basket(&case.manager).await;
    assert!(item(&basket, line_id)["provider_id"].is_null());
}

async fn outlay_dates(
    case: &Case,
    line: Uuid,
) -> (Option<chrono::NaiveDate>, Option<chrono::NaiveDate>) {
    sqlx::query_as(
        r#"SELECT line.service_date, external.invoice_date
           FROM order_leistungen line
           JOIN external_invoices external
             ON external.order_leistung_id = line.id AND external.status <> 'cancelled'
           WHERE line.id = $1"#,
    )
    .bind(line)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn an_undated_outlay_stays_undated_and_its_later_day_moves_the_supplier_invoice_date() {
    let Some(case) = case().await else {
        return;
    };
    let (status, created) = case
        .add(
            &case.manager,
            json!({
                "kind": "kostenuebernahme",
                "description": "Apotheke am Dom, Rezept 9",
                "amount_gross": "45,10",
                "outlay_kind": "patient_invoice",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let outlay = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    let basket = case.basket(&case.manager).await;
    assert!(
        item(&basket, outlay)["service_date"].is_null(),
        "{basket:?}"
    );
    assert_eq!(outlay_dates(&case, outlay).await, (None, None));

    let (status, body) = case
        .patch(&case.manager, outlay, json!({ "invoice_note": "Rezept 9" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(outlay_dates(&case, outlay).await, (None, None));

    let day = |text: String| chrono::NaiveDate::parse_from_str(&text, "%Y-%m-%d").unwrap();
    let (status, body) = case
        .patch(
            &case.manager,
            outlay,
            json!({ "service_date": days_ago(2) }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(
        outlay_dates(&case, outlay).await,
        (Some(day(days_ago(2))), Some(day(days_ago(2))))
    );
    let (status, body) = case
        .patch(
            &case.manager,
            outlay,
            json!({ "service_date": days_ago(3) }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(
        outlay_dates(&case, outlay).await,
        (Some(day(days_ago(3))), Some(day(days_ago(3))))
    );
    let (status, body) = case
        .patch(&case.manager, outlay, json!({ "service_date": "" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(outlay_dates(&case, outlay).await, (None, None));
    sqlx::query("UPDATE external_invoices SET invoice_date = $2 WHERE order_leistung_id = $1")
        .bind(outlay)
        .bind(day(days_ago(9)))
        .execute(&case.ctx.pool)
        .await
        .unwrap();
    let (status, body) = case
        .patch(
            &case.manager,
            outlay,
            json!({ "service_date": days_ago(1) }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(
        outlay_dates(&case, outlay).await,
        (Some(day(days_ago(1))), Some(day(days_ago(9))))
    );
    let (status, body) = case
        .patch(&case.manager, outlay, json!({ "service_date": "" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");

    let (status, invoice) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [{ "order_leistung_id": outlay, "quantity": 1 }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invoice:?}");
    let invoice_id = invoice["id"].as_str().unwrap().to_string();
    let (status, released) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &case.ceo,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released:?}");
    assert_eq!(outlay_dates(&case, outlay).await.0, None);
    let request = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/invoices/{invoice_id}/pdf"))
        .header("Authorization", &case.ceo)
        .body(Body::empty())
        .unwrap();
    let response = case.ctx.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(text.contains("Kostenübernahme"), "{text}");
}

#[tokio::test]
async fn an_item_on_a_draft_invoice_leaves_the_basket_sums() {
    let Some(case) = case().await else {
        return;
    };
    let hours = case
        .add_ok(
            &case.manager,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 2, "service_date": days_ago(1) }),
        )
        .await;
    let outlay = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "kostenuebernahme",
                "description": "Klinik Rechnung 5",
                "amount_gross": "80.00",
                "paid_on": days_ago(1),
                "outlay_kind": "subcontractor",
            }),
        )
        .await;
    let before = case.basket(&case.billing).await;
    let created_on: chrono::NaiveDate = sqlx::query_scalar(
        "SELECT (created_at AT TIME ZONE 'Europe/Berlin')::date FROM orders WHERE id = $1",
    )
    .bind(case.order_id)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(before["order_created_on"], created_on.to_string());
    let hours_gross = money(&item(&before, hours)["gross"]);
    assert_eq!(money(&before["sums"]["services"]["gross"]), hours_gross);
    assert_eq!(
        money(&before["sums"]["kostenuebernahme"]["gross"]),
        dec("80.00")
    );
    assert_eq!(
        money(&before["sums"]["total_gross"]),
        hours_gross + dec("80.00")
    );

    let (status, draft) = call(
        &case.ctx.app,
        "POST",
        &format!("/api/v1/patients/{}/billing-invoices", case.patient_id),
        &case.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [],
            "external_invoice_ids": [],
            "order_services": [{ "order_leistung_id": outlay, "quantity": 1 }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft:?}");
    let after = case.basket(&case.billing).await;
    assert_eq!(item(&after, outlay)["on_invoice"], true, "{after:?}");
    assert_eq!(
        money(&after["sums"]["kostenuebernahme"]["gross"]),
        Decimal::ZERO,
        "{after:?}"
    );
    assert_eq!(
        money(&after["sums"]["kostenuebernahme_subcontractor"]["gross"]),
        Decimal::ZERO
    );
    assert_eq!(money(&after["sums"]["services"]["gross"]), hours_gross);
    assert_eq!(money(&after["sums"]["total_gross"]), hours_gross);
}

async fn outlay_documents(case: &Case, line: Uuid) -> (Option<Uuid>, Option<Uuid>) {
    sqlx::query_as(
        r#"SELECT line.external_document_id, external.source_document_id
           FROM order_leistungen line
           JOIN external_invoices external ON external.order_leistung_id = line.id
           WHERE line.id = $1"#,
    )
    .bind(line)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_receipt_added_later_is_the_outlays_and_its_supplier_invoices_document() {
    let Some(case) = case().await else {
        return;
    };
    let outlay = case
        .add_ok(
            &case.manager,
            json!({
                "kind": "kostenuebernahme",
                "description": "Apotheke am Dom, Rezept 10",
                "amount_gross": "12.40",
                "paid_on": days_ago(1),
                "outlay_kind": "patient_invoice",
            }),
        )
        .await;
    assert_eq!(outlay_documents(&case, outlay).await, (None, None));
    let receipt = case.seed_document("Rezept 10").await;
    let (status, body) = case
        .patch(&case.manager, outlay, json!({ "document_id": receipt }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(
        outlay_documents(&case, outlay).await,
        (Some(receipt), Some(receipt))
    );
    let basket = case.basket(&case.manager).await;
    assert_eq!(item(&basket, outlay)["document_id"], receipt.to_string());
    let better = case.seed_document("Rezept 10 (Scan)").await;
    let (status, body) = case
        .patch(&case.manager, outlay, json!({ "document_id": better }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(
        outlay_documents(&case, outlay).await,
        (Some(better), Some(better))
    );

    let hours = case
        .add_ok(
            &case.manager,
            json!({ "kind": "service", "agency_service_id": case.interpreter_hours,
                    "quantity": 1, "service_date": days_ago(1) }),
        )
        .await;
    let other = case.seed_document("Kein Beleg").await;
    let (status, body) = case
        .patch(&case.manager, hours, json!({ "document_id": other }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
}

#[tokio::test]
async fn an_estimate_line_is_billed_with_a_raised_discount_only_as_a_whole() {
    let Some(case) = case().await else {
        return;
    };
    sqlx::query(
        r#"UPDATE order_leistungen
           SET status = 'approved', delivered_at = now(), approved_at = now()
           WHERE id = $1"#,
    )
    .bind(case.planned_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(
        money(&item(&case.basket(&case.billing).await, case.planned_id)["net"]),
        dec("380")
    );
    let interim = |quantity: u32, discount: &str| {
        json!({
            "request_id": Uuid::new_v4(),
            "order_id": case.order_id,
            "quote_id": case.quote_id,
            "invoice_type": "interim",
            "line_items": [{ "line_index": 0, "quantity": quantity, "discount_percent": discount }],
            "external_invoice_ids": [],
        })
    };
    let path = format!("/api/v1/patients/{}/billing-invoices", case.patient_id);

    let (status, refused) = call(
        &case.ctx.app,
        "POST",
        &path,
        &case.billing,
        Some(interim(1, "10")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused:?}");
    assert_eq!(refused["error"], "estimate_discount_whole_line");

    let (status, created) = call(
        &case.ctx.app,
        "POST",
        &path,
        &case.billing,
        Some(interim(4, "10")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let lines = created["line_items"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(money(&lines[0]["discount_percent"]), dec("10"), "{lines:?}");
    assert_eq!(money(&lines[0]["line_net"]), dec("342"), "{lines:?}");
    let line = item(&case.basket(&case.billing).await, case.planned_id).clone();
    assert_eq!(money(&line["open_quantity"]), dec("0"), "{line:?}");
}

impl Case {
    async fn seed_filed_document(
        &self,
        name: &str,
        patient_id: Uuid,
        order_id: Option<Uuid>,
        art: &str,
        category: &str,
        is_medical: bool,
    ) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            r#"INSERT INTO documents (
                   id, version_root_document_id, auto_name, art, category, uploaded_by,
                   patient_id, order_id, is_medical, mime_type
               ) VALUES ($1, $1, $2, $3, $4, $5, $6, $7, $8, 'application/pdf')"#,
        )
        .bind(id)
        .bind(name)
        .bind(art)
        .bind(category)
        .bind(self.ctx.admin_id)
        .bind(patient_id)
        .bind(order_id)
        .bind(is_medical)
        .execute(&self.ctx.pool)
        .await
        .unwrap();
        id
    }

    async fn linkable(&self, token: &str) -> (StatusCode, Value) {
        call(
            &self.ctx.app,
            "GET",
            &format!("/api/v1/orders/{}/basket/documents", self.order_id),
            token,
            None,
        )
        .await
    }

    async fn second_order(&self) -> Uuid {
        sqlx::query_scalar(
            r#"INSERT INTO orders (order_number, patient_id, created_by, phase, status)
               VALUES ($1, $2, $3, 'execution', 'active')
               RETURNING id"#,
        )
        .bind(format!("B2-{}", Uuid::new_v4().simple()))
        .bind(self.patient_id)
        .bind(self.ctx.admin_id)
        .fetch_one(&self.ctx.pool)
        .await
        .unwrap()
    }

    async fn other_patient(&self) -> Uuid {
        sqlx::query_scalar(
            r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
               VALUES ($1, 'Fremd', 'Beispiel', '1981-01-01', 'male', $2)
               RETURNING id"#,
        )
        .bind(format!("P-FREMD-{}", Uuid::new_v4().simple()))
        .bind(self.ctx.admin_id)
        .fetch_one(&self.ctx.pool)
        .await
        .unwrap()
    }
}

fn outlay_with(document_id: Uuid) -> Value {
    json!({
        "kind": "kostenuebernahme",
        "description": "Apotheke (Testfall)",
        "amount_gross": "45.10",
        "outlay_kind": "patient_invoice",
        "document_id": document_id,
    })
}

fn listed(documents: &Value, id: Uuid) -> Option<&Value> {
    documents["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id.to_string())
}

#[tokio::test]
async fn an_outlay_links_a_document_already_filed_without_a_copy_and_removal_keeps_it() {
    let Some(case) = case().await else {
        return;
    };
    let document = case
        .seed_filed_document(
            "Rechnung Radiologie.pdf",
            case.patient_id,
            None,
            "invoice_document",
            "finance",
            false,
        )
        .await;
    let unsorted = case
        .seed_filed_document(
            "scan.pdf",
            case.patient_id,
            None,
            "uploaded_document",
            "other",
            false,
        )
        .await;
    let count = || async {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM documents WHERE patient_id = $1")
            .bind(case.patient_id)
            .fetch_one(&case.ctx.pool)
            .await
            .unwrap()
    };
    let before = count().await;
    for token in [&case.manager, &case.billing, &case.ceo] {
        let (status, documents) = case.linkable(token).await;
        assert_eq!(status, StatusCode::OK, "{documents:?}");
        let found = listed(&documents, document).expect("the patient document is offered");
        assert_eq!(found["in_use"], false);
        assert_eq!(found["on_order"], false);
    }
    let (_, documents) = case.linkable(&case.manager).await;
    assert!(listed(&documents, unsorted).is_some());

    let line = case.add_ok(&case.billing, outlay_with(document)).await;
    let basket = case.basket(&case.billing).await;
    assert_eq!(item(&basket, line)["document_id"], document.to_string());
    assert_eq!(count().await, before, "no copy is made");
    let supplier: Option<Uuid> = sqlx::query_scalar(
        "SELECT source_document_id FROM external_invoices WHERE order_leistung_id = $1",
    )
    .bind(line)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(supplier, Some(document));
    let audited: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM audit_log
           WHERE action = 'add_order_basket_item' AND entity_id = $1
             AND context->>'document_id' = $2"#,
    )
    .bind(line)
    .bind(document.to_string())
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    let (_, documents) = case.linkable(&case.manager).await;
    assert_eq!(listed(&documents, document).unwrap()["in_use"], true);
    let (status, refused) = case.add(&case.manager, outlay_with(document)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused:?}");
    assert_eq!(refused["error"], "basket_document_in_use");

    // a later edit of the linked document keeps working
    sqlx::query("UPDATE documents SET order_id = order_id, auto_name = 'Umbenannt' WHERE id = $1")
        .bind(document)
        .execute(&case.ctx.pool)
        .await
        .unwrap();

    let (status, removed) = case.delete(&case.manager, line).await;
    assert_eq!(status, StatusCode::OK, "{removed:?}");
    let kept: (Option<Uuid>, bool) = sqlx::query_as(
        "SELECT order_id, file_deleted_at IS NULL AND status = 'active' FROM documents WHERE id = $1",
    )
    .bind(document)
    .fetch_one(&case.ctx.pool)
    .await
    .unwrap();
    assert_eq!(kept, (None, true));

    // the cancelled supplier invoice does not hold the document's filing
    let second = case.second_order().await;
    for order in [Some(second), Some(second), None] {
        sqlx::query("UPDATE documents SET order_id = $2 WHERE id = $1")
            .bind(document)
            .bind(order)
            .execute(&case.ctx.pool)
            .await
            .unwrap();
    }

    let again = case.add_ok(&case.manager, outlay_with(document)).await;
    let (_, documents) = case.linkable(&case.manager).await;
    let offered = documents["items"].as_array().unwrap();
    assert_eq!(
        offered
            .iter()
            .filter(|item| item["id"] == document.to_string())
            .count(),
        1
    );
    assert_eq!(listed(&documents, document).unwrap()["in_use"], true);
    let refiled = sqlx::query("UPDATE documents SET order_id = $2 WHERE id = $1")
        .bind(document)
        .bind(second)
        .execute(&case.ctx.pool)
        .await;
    assert!(refiled.is_err(), "a linked document stays in its context");
    assert_eq!(
        item(&case.basket(&case.manager).await, again)["document_id"],
        document.to_string()
    );
}

#[tokio::test]
async fn the_basket_takes_only_invoice_documents_of_its_order_or_patient() {
    let Some(case) = case().await else {
        return;
    };
    let stranger = case.other_patient().await;
    let second = case.second_order().await;
    let file =
        |name: &'static str, patient, order, art: &'static str, category: &'static str, medical| {
            case.seed_filed_document(name, patient, order, art, category, medical)
        };
    let foreign = file(
        "fremd.pdf",
        stranger,
        None,
        "invoice_document",
        "finance",
        false,
    )
    .await;
    let other_order = file(
        "anderer Auftrag.pdf",
        case.patient_id,
        Some(second),
        "invoice_document",
        "finance",
        false,
    )
    .await;
    let medical = file(
        "Befund.pdf",
        case.patient_id,
        Some(case.order_id),
        "medical_report",
        "medical",
        true,
    )
    .await;
    let passport = file(
        "Pass.pdf",
        case.patient_id,
        None,
        "passport",
        "personal",
        false,
    )
    .await;
    let own = case.seed_document("eigene Rechnung.pdf").await;

    let (status, documents) = case.linkable(&case.ceo).await;
    assert_eq!(status, StatusCode::OK, "{documents:?}");
    assert!(listed(&documents, own).is_some());
    for hidden in [foreign, other_order, medical, passport] {
        assert!(listed(&documents, hidden).is_none(), "{documents:?}");
        let (status, refused) = case.add(&case.ceo, outlay_with(hidden)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused:?}");
    }

    let line = case.add_ok(&case.ceo, outlay_with(own)).await;
    for refused_document in [foreign, other_order, medical, passport] {
        let (status, refused) = case
            .patch(&case.ceo, line, json!({ "document_id": refused_document }))
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused:?}");
    }
    let replacement = case
        .seed_filed_document(
            "Ersatz.pdf",
            case.patient_id,
            None,
            "invoice_document",
            "finance",
            false,
        )
        .await;
    let (status, changed) = case
        .patch(&case.ceo, line, json!({ "document_id": replacement }))
        .await;
    assert_eq!(status, StatusCode::OK, "{changed:?}");
    let (status, unchanged) = case
        .patch(&case.ceo, line, json!({ "document_id": replacement }))
        .await;
    assert_eq!(status, StatusCode::OK, "{unchanged:?}");
}

#[tokio::test]
async fn a_document_closed_to_the_user_is_neither_offered_nor_linked() {
    let Some(case) = case().await else {
        return;
    };
    for token in [&case.concierge, &case.interpreter] {
        let (status, _) = case.linkable(token).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let closed = case.seed_document("gesperrt.pdf").await;
    let open = case.seed_document("offen.pdf").await;
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
               user_id, granted_for_role, resource_type, scope_type, resource_id,
               capability, effect, reason, granted_by
           ) VALUES ($1, 'patient_manager', 'document', 'record', $2, 'view', 'deny', 'Testfall', $3)"#,
    )
    .bind(case.manager_id)
    .bind(closed)
    .bind(case.ctx.admin_id)
    .execute(&case.ctx.pool)
    .await
    .unwrap();

    let (_, documents) = case.linkable(&case.manager).await;
    assert!(listed(&documents, closed).is_none());
    assert!(listed(&documents, open).is_some());
    let (status, refused) = case.add(&case.manager, outlay_with(closed)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused:?}");
    let line = case.add_ok(&case.manager, outlay_with(open)).await;
    let (status, refused) = case
        .patch(&case.manager, line, json!({ "document_id": closed }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused:?}");
    case.add_ok(&case.billing, outlay_with(closed)).await;
}
