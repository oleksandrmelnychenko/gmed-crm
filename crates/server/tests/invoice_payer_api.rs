//! Invoice to the payer instead of the patient: the recipient is frozen at
//! release, release checks (address, minor, contracting party, advances),
//! payer inheritance, relation guards, audit and the recipient statement.

use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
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

fn unique_tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

fn bearer(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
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

/// A synthetic patient; `address` gives a full German postal address.
async fn seed_patient(
    pool: &PgPool,
    created_by: Uuid,
    tag: &str,
    birth_date: &str,
    address: bool,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (
                patient_id, first_name, last_name, birth_date, gender, created_by,
                address_street, address_zip, address_city, address_country
           ) VALUES ($1, $2, 'Muster', $3::date, 'diverse', $4, $5, $6, $7, $8)
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("Kind {tag}"))
    .bind(birth_date)
    .bind(created_by)
    .bind(address.then_some("Hauptstraße 1"))
    .bind(address.then_some("80331"))
    .bind(address.then_some("München"))
    .bind(address.then_some("Deutschland"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_relation(
    pool: &PgPool,
    patient_id: Uuid,
    name: &str,
    relation_type: &str,
    related_patient_id: Option<Uuid>,
    address: bool,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patient_relations (
                patient_id, related_patient_id, related_name, relation_type, email,
                address_street, address_zip, address_city, address_country
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id"#,
    )
    .bind(patient_id)
    .bind(related_patient_id)
    .bind(name)
    .bind(relation_type)
    .bind(format!(
        "{}@example.test",
        name.to_lowercase().replace(' ', ".")
    ))
    .bind(address.then_some("Nebenweg 2"))
    .bind(address.then_some("10115"))
    .bind(address.then_some("Berlin"))
    .bind(address.then_some("Deutschland"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_order(pool: &PgPool, patient_id: Uuid, created_by: Uuid, tag: &str) -> Uuid {
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
           VALUES ($1, $2, 'execution', 'active', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE orders
           SET package_coverage_status = 'not_covered',
               package_coverage_note = 'test package gate',
               package_coverage_decided_by = $2,
               package_coverage_decided_at = now()
           WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(created_by)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO order_leistungen (order_id, description, quantity, unit_price, vat_rate, status)
           VALUES ($1, 'Begleitung', 1, 100, 19, 'approved')"#,
    )
    .bind(order_id)
    .execute(pool)
    .await
    .unwrap();
    order_id
}

async fn create_quote(app: &axum::Router, auth: &str, order_id: Uuid) -> String {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/orders/{order_id}/quotes"),
        auth,
        Some(json!({ "notes": "payer test" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["id"].as_str().unwrap().to_string()
}

async fn create_draft(app: &axum::Router, auth: &str, quote_id: &str, invoice_type: &str) -> Value {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/quotes/{quote_id}/invoices"),
        auth,
        Some(json!({ "invoice_type": invoice_type })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

/// Releases a draft; the payer's identification papers are filed first, so
/// the other release checks are what a test sees.
async fn release(fx: &Fixture, auth: &str, invoice_id: &str, extra: Value) -> (StatusCode, Value) {
    identify_invoice_payer(&fx.pool, invoice_id).await;
    release_unidentified(&fx.app, auth, invoice_id, extra).await
}

async fn release_unidentified(
    app: &axum::Router,
    auth: &str,
    invoice_id: &str,
    extra: Value,
) -> (StatusCode, Value) {
    let mut payload = json!({ "status": "sent" });
    if let (Some(payload), Some(extra)) = (payload.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            payload.insert(key.clone(), value.clone());
        }
    }
    json_request(
        app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        auth,
        Some(payload),
    )
    .await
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
                   signed_at, version_root_document_id, version_number, uploaded_by,
                   created_at
               )
               SELECT doc_id, i.patient_id, i.order_id, $2, $2 || '.pdf', $2, 'finance',
                      'active', 'internal', false, 'application/pdf', $3,
                      CASE WHEN $4 THEN now() END, doc_id, 1,
                      (SELECT id FROM users ORDER BY created_at LIMIT 1),
                      -- Filed after the payer was set, also when the database
                      -- clock steps back between two statements (WSL/CI): the
                      -- release compares the papers' age with the payer's.
                      GREATEST(
                          now(),
                          COALESCE(GREATEST(i.payer_updated_at, o.payer_updated_at), now())
                              + interval '1 millisecond'
                      )
               FROM invoices i
               LEFT JOIN orders o ON o.id = i.order_id
               CROSS JOIN (SELECT gen_random_uuid() AS doc_id) fresh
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

async fn set_invoice_payer(
    app: &axum::Router,
    auth: &str,
    invoice_id: &str,
    payer: Value,
) -> (StatusCode, Value) {
    json_request(
        app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/payer"),
        auth,
        Some(payer),
    )
    .await
}

/// The patient's lead, converted, with its payer declaration linked to the
/// patient: Viktor Zahler pays as a third party (`third_party`), or the
/// patient pays (`self`).
async fn seed_converted_declaration(pool: &PgPool, patient_id: Uuid, payer_kind: &str) -> Uuid {
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, date_of_birth, legal_sex,
                              qualification_status, compliance_status, intake_source,
                              converted_patient_id, status_changed_at)
           VALUES ('Kind', 'Muster', $1, DATE '1980-05-05', 'diverse', 'converted', 'signed',
                   'staff_wizard', $2, now() - interval '1 hour')
           RETURNING id"#,
    )
    .bind(format!("lead-{}@example.com", Uuid::new_v4().simple()))
    .bind(patient_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let third_party = payer_kind == "third_party";
    sqlx::query(
        r#"INSERT INTO lead_payer_declarations (
               lead_id, patient_id, payer_kind, payer_type, first_name, last_name, date_of_birth,
               street, zip, city, country, citizenships, relationship_kind, email,
               source_of_funds, payer_informed_at)
           VALUES ($1, $2, $3,
                   CASE WHEN $4 THEN 'person' END, CASE WHEN $4 THEN 'Viktor' END,
                   CASE WHEN $4 THEN 'Zahler' END, CASE WHEN $4 THEN DATE '1970-05-01' END,
                   CASE WHEN $4 THEN 'Ringstr. 9' END, CASE WHEN $4 THEN '1010' END,
                   CASE WHEN $4 THEN 'Wien' END, CASE WHEN $4 THEN 'AT' END,
                   CASE WHEN $4 THEN '{AT}'::text[] ELSE '{}'::text[] END,
                   CASE WHEN $4 THEN 'relative' END,
                   CASE WHEN $4 THEN 'viktor.zahler@example.com' END,
                   'employment', CASE WHEN $4 THEN now() END)"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .bind(payer_kind)
    .bind(third_party)
    .execute(pool)
    .await
    .unwrap();
    lead_id
}

struct Fixture {
    app: axum::Router,
    pool: PgPool,
    admin_id: Uuid,
    billing: String,
    manager: String,
    tag: String,
}

async fn fixture(prefix: &str) -> Option<Fixture> {
    let (app, pool, admin_id) = test_context().await?;
    let tag = unique_tag(prefix);
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let manager_id = seed_user(&pool, &tag, "ceo").await;
    Some(Fixture {
        app,
        pool,
        admin_id,
        billing: bearer(billing_id, "billing"),
        manager: bearer(manager_id, "ceo"),
        tag,
    })
}

#[tokio::test]
async fn released_recipient_is_frozen_and_survives_relation_changes() {
    let Some(fx) = fixture("payer-frozen").await else {
        return;
    };
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1980-05-05", true).await;
    let relation = seed_relation(&fx.pool, patient, "Olga Zahler", "sibling", None, true).await;
    let order = seed_order(&fx.pool, patient, fx.admin_id, &fx.tag).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let invoice_id = draft["id"].as_str().unwrap().to_string();

    let (status, body) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        json!({ "payer_patient_relation_id": relation, "payer_role": "cost_bearer" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["recipient"]["name"], "Olga Zahler");
    assert_eq!(body["recipient"]["street"], "Nebenweg 2");
    // Kostenübernehmer: the adult patient stays the Leistungsempfänger.
    assert_eq!(
        body["recipient"]["service_recipient_name"],
        format!("Kind {} Muster", fx.tag)
    );

    let (status, released) = release(&fx, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{released}");
    let snapshot: Value =
        sqlx::query_scalar("SELECT recipient_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&invoice_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(snapshot["name"], "Olga Zahler");
    assert_eq!(snapshot["captured"], "release");
    assert_eq!(snapshot["payer_role"], "cost_bearer");

    // API: the payer of a released invoice cannot change.
    let (status, _) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        json!({ "payer_contact_name": "Someone Else" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    // Database: a raw UPDATE is rejected by the trigger as well.
    let raw = sqlx::query("UPDATE invoices SET payer_contact_name = 'Direct' WHERE id = $1::uuid")
        .bind(&invoice_id)
        .execute(&fx.pool)
        .await;
    assert!(
        raw.is_err(),
        "payer columns of a released invoice are frozen"
    );
    let raw = sqlx::query(
        "UPDATE invoices SET recipient_snapshot = '{\"name\":\"x\"}'::jsonb WHERE id = $1::uuid",
    )
    .bind(&invoice_id)
    .execute(&fx.pool)
    .await;
    assert!(raw.is_err(), "the recipient snapshot is frozen");

    // The relation can be renamed (later documents keep the frozen name) but
    // not deleted or repointed.
    sqlx::query("UPDATE patient_relations SET related_name = 'Renamed', address_city = 'Hamburg' WHERE id = $1")
        .bind(relation)
        .execute(&fx.pool)
        .await
        .unwrap();
    let (status, detail) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &fx.billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["recipient"]["name"], "Olga Zahler");
    assert_eq!(detail["recipient"]["city"], "Berlin");
    assert_eq!(detail["recipient"]["frozen"], true);

    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/patients/{patient}/relations/{relation}/delete"),
        &fx.manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "relation_used_by_released_invoice");
    let other = seed_patient(
        &fx.pool,
        fx.admin_id,
        &format!("{}-o", fx.tag),
        "1970-01-01",
        true,
    )
    .await;
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/patients/{patient}/relations/{relation}/update"),
        &fx.manager,
        Some(json!({
            "related_patient_id": other,
            "related_name": "Renamed",
            "relation_type": "sibling"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // A credit note keeps the original recipient (snapshot).
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/credit-notes"),
        &fx.billing,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": 10,
            "reason": "Kulanz",
            "issued_on": gmed_server::app_time::today().to_string(),
            "portal_visible": true
        })),
    )
    .await;
    assert!(status.is_success(), "credit note: {status} {body}");
    let (status, detail) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &fx.billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["recipient"]["name"], "Olga Zahler");
}

#[tokio::test]
async fn release_requires_a_full_recipient_address() {
    let Some(fx) = fixture("payer-address").await else {
        return;
    };
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1980-05-05", false).await;
    let order = seed_order(&fx.pool, patient, fx.admin_id, &fx.tag).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    assert_eq!(
        draft["release_checks"]["warnings"][0]["code"],
        "recipient_address_incomplete"
    );

    let (status, body) = release(&fx, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "recipient_address_incomplete");
    assert_eq!(body["missing"], json!(["street", "zip", "city", "country"]));

    // A payer without country is not enough either (no Kleinbetragsrechnung).
    let (status, _) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        json!({
            "payer_contact_name": "Ivan Zahler",
            "payer_address_street": "Kyivska 5",
            "payer_address_zip": "01001",
            "payer_address_city": "Kyiv",
            "payer_role": "cost_bearer"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = release(&fx, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["missing"], json!(["country"]));

    let (status, _) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        json!({
            "payer_contact_name": "Ivan Zahler",
            "payer_contact_email": "ivan@example",
        }),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid e-mail is refused"
    );
}

#[tokio::test]
async fn minor_patient_invoices_go_to_the_parents_by_default() {
    let Some(fx) = fixture("payer-minor").await else {
        return;
    };
    let child = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "2016-03-04", true).await;
    let mother = seed_relation(&fx.pool, child, "Erika Muster", "parent", None, true).await;
    let _father = seed_relation(&fx.pool, child, "Max Muster", "parent", None, true).await;
    let order = seed_order(&fx.pool, child, fx.admin_id, &fx.tag).await;

    // The contracting party of a minor defaults to the legal representatives.
    let (status, party) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/orders/{order}/contracting-party"),
        &fx.manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{party}");
    assert_eq!(party["contracting_party"]["kind"], "legal_representatives");
    assert_eq!(
        party["contracting_party"]["debtor_name"],
        "Erika Muster und Max Muster"
    );

    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    assert_eq!(draft["payer"]["patient_relation_id"], mother.to_string());
    assert_eq!(draft["payer"]["role"], "contracting_party");
    assert_eq!(draft["recipient"]["name"], "Erika Muster");
    assert_eq!(draft["payer"]["order_contact_name"], Value::Null, "{draft}");
    // A paying parent is no third party: the invoice stays in the minor's
    // portal, which the parents use (owner 2026-11-04, QA A-6).
    assert_eq!(draft["portal_visible"], true, "{draft}");
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    let (status, body) = release(&fx, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // A third party who pays: hidden from the child's portal by default
    // (owner decision 2026-10-01).
    let order = seed_order(&fx.pool, child, fx.admin_id, &format!("{}-3", fx.tag)).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let third_id = draft["id"].as_str().unwrap().to_string();
    let (status, body) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &third_id,
        json!({
            "payer_contact_name": "Oma Muster",
            "payer_role": "cost_bearer",
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, third) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/invoices/{third_id}"),
        &fx.billing,
        None,
    )
    .await;
    assert_eq!(third["portal_visible"], false, "{third}");
    assert_eq!(third["pdf_visible_to_patient"], false, "{third}");

    // Without a payer the minor would receive the invoice: confirm first.
    let order = seed_order(&fx.pool, child, fx.admin_id, &format!("{}-2", fx.tag)).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    let (status, _) = set_invoice_payer(&fx.app, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = release(&fx, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "minor_patient_recipient");
    assert_eq!(body["confirm_field"], "confirm_minor_recipient");
    let (status, body) = release(
        &fx,
        &fx.billing,
        &invoice_id,
        json!({ "confirm_minor_recipient": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let snapshot: Value =
        sqlx::query_scalar("SELECT recipient_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&invoice_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert!(snapshot["confirmations"]["minor_patient_recipient"]["by"].is_string());

    // An invoice without an order inherits the same default.
    let mut conn = fx.pool.acquire().await.unwrap();
    let inherited =
        gmed_server::routes::invoices::payer::inherited_invoice_payer(&mut conn, None, child)
            .await
            .unwrap();
    assert_eq!(inherited.source, "contracting_party");
    assert_eq!(inherited.record.payer_patient_relation_id, Some(mother));

    // An explicit default payer wins; a minor without any guardian has none.
    let grandma = seed_relation(&fx.pool, child, "Oma Muster", "relative", None, true).await;
    sqlx::query("UPDATE patient_relations SET is_default_payer = true WHERE id = $1")
        .bind(grandma)
        .execute(&fx.pool)
        .await
        .unwrap();
    let inherited =
        gmed_server::routes::invoices::payer::inherited_invoice_payer(&mut conn, None, child)
            .await
            .unwrap();
    assert_eq!(inherited.source, "default_payer");
    assert_eq!(inherited.record.payer_patient_relation_id, Some(grandma));
    assert_eq!(
        inherited.record.payer_role, None,
        "not the contracting party"
    );
    let orphan = seed_patient(
        &fx.pool,
        fx.admin_id,
        &format!("{}-o", fx.tag),
        "2015-01-01",
        true,
    )
    .await;
    let inherited =
        gmed_server::routes::invoices::payer::inherited_invoice_payer(&mut conn, None, orphan)
            .await
            .unwrap();
    assert!(inherited.minor_without_payer);
}

#[tokio::test]
async fn the_declared_third_party_pays_the_invoice_after_the_default_payer_and_before_the_parents()
{
    let Some(fx) = fixture("payer-declared").await else {
        return;
    };

    // An adult whose lead declared Viktor Zahler: the draft of an order
    // without a payer goes to him as cost bearer, with the declared address.
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1980-05-05", true).await;
    seed_converted_declaration(&fx.pool, patient, "third_party").await;
    let order = seed_order(&fx.pool, patient, fx.admin_id, &fx.tag).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "advance").await;
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    assert_eq!(draft["payer"]["contact_name"], "Viktor Zahler", "{draft}");
    assert_eq!(draft["payer"]["role"], "cost_bearer");
    assert_eq!(draft["payer"]["patient_relation_id"], Value::Null);
    assert_eq!(draft["recipient"]["kind"], "contact");
    assert_eq!(draft["recipient"]["name"], "Viktor Zahler");
    assert_eq!(draft["recipient"]["city"], "Wien");
    assert_eq!(draft["recipient"]["email"], "viktor.zahler@example.com");
    assert_eq!(
        draft["recipient"]["service_recipient_name"],
        format!("Kind {} Muster", fx.tag),
        "the adult patient stays the Leistungsempfänger"
    );

    // Billing may still clear the payer of the draft: an empty body means
    // "the patient receives the invoice", as before.
    let (status, cleared) = set_invoice_payer(&fx.app, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert_eq!(cleared["payer"]["contact_name"], Value::Null, "{cleared}");
    assert_eq!(cleared["recipient"]["kind"], "patient");

    // A second draft starts with the declared payer again and releases to
    // him: the frozen recipient names the declared third party. The final
    // comes second, no advance goes beside a final (QA 2026-11-01, X1 N1).
    let second = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let second_id = second["id"].as_str().unwrap().to_string();
    assert_eq!(second["payer"]["contact_name"], "Viktor Zahler", "{second}");
    let (status, released) = release(&fx, &fx.billing, &second_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{released}");
    let snapshot: Value =
        sqlx::query_scalar("SELECT recipient_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&second_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(snapshot["name"], "Viktor Zahler");
    assert_eq!(snapshot["kind"], "contact");
    assert_eq!(snapshot["payer_role"], "cost_bearer");
    assert_eq!(snapshot["city"], "Wien");

    // A minor whose parents are recorded: the declaration beats the parents
    // as contracting party; a default payer set by staff beats the
    // declaration.
    let child = seed_patient(
        &fx.pool,
        fx.admin_id,
        &format!("{}-c", fx.tag),
        "2016-03-04",
        true,
    )
    .await;
    let mother = seed_relation(&fx.pool, child, "Erika Muster", "parent", None, true).await;
    seed_converted_declaration(&fx.pool, child, "third_party").await;
    let mut conn = fx.pool.acquire().await.unwrap();
    let inherited =
        gmed_server::routes::invoices::payer::inherited_invoice_payer(&mut conn, None, child)
            .await
            .unwrap();
    assert_eq!(inherited.source, "payer_declaration");
    assert_eq!(
        inherited.record.contact_name.as_deref(),
        Some("Viktor Zahler")
    );
    assert_eq!(inherited.record.payer_role.as_deref(), Some("cost_bearer"));
    assert!(!inherited.minor_without_payer);
    let child_order = seed_order(&fx.pool, child, fx.admin_id, &format!("{}-c", fx.tag)).await;
    let child_quote = create_quote(&fx.app, &fx.manager, child_order).await;
    let child_draft = create_draft(&fx.app, &fx.billing, &child_quote, "final").await;
    assert_eq!(
        child_draft["payer"]["contact_name"], "Viktor Zahler",
        "{child_draft}"
    );
    assert_eq!(
        child_draft["recipient"]["service_recipient_name"],
        "Erika Muster"
    );
    sqlx::query("UPDATE patient_relations SET is_default_payer = true WHERE id = $1")
        .bind(mother)
        .execute(&fx.pool)
        .await
        .unwrap();
    let inherited =
        gmed_server::routes::invoices::payer::inherited_invoice_payer(&mut conn, None, child)
            .await
            .unwrap();
    assert_eq!(inherited.source, "default_payer");
    assert_eq!(inherited.record.payer_patient_relation_id, Some(mother));
    assert_eq!(
        inherited.record.payer_role.as_deref(),
        Some("contracting_party")
    );

    // A self-payer declaration sets nothing: the parents as before.
    let own = seed_patient(
        &fx.pool,
        fx.admin_id,
        &format!("{}-s", fx.tag),
        "2016-03-04",
        true,
    )
    .await;
    let own_mother = seed_relation(&fx.pool, own, "Erika Muster", "parent", None, true).await;
    seed_converted_declaration(&fx.pool, own, "self").await;
    let inherited =
        gmed_server::routes::invoices::payer::inherited_invoice_payer(&mut conn, None, own)
            .await
            .unwrap();
    assert_eq!(inherited.source, "contracting_party");
    assert_eq!(inherited.record.payer_patient_relation_id, Some(own_mother));
}

/// Section 7 of the lead's form — where the invoice goes and, for `other`,
/// the party at that address — as the invoice recipient it is read from
/// (`lead_invoice_recipients`, the one source since 2026-10-23), in the row
/// shape migration `20261023100000` gives an older request: `self`, the
/// payer who receives and pays it (`payer`), or a party at another address
/// that does not pay, its name as written (`other`). `None` removes the row.
async fn set_invoice_to(
    pool: &PgPool,
    lead_id: Uuid,
    invoice_to: Option<&str>,
    name: Option<&str>,
) {
    sqlx::query("DELETE FROM lead_invoice_recipients WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    let Some(invoice_to) = invoice_to else {
        return;
    };
    sqlx::query(
        r#"INSERT INTO lead_invoice_recipients (
               lead_id, recipient, recipient_is_payer, recipient_type, first_name, last_name,
               organisation_name, street, zip, city, country, email, legacy_name,
               from_section_seven)
           SELECT d.lead_id,
                  CASE WHEN $2::text = 'self' THEN 'self' ELSE 'third_party' END,
                  $2::text <> 'other',
                  CASE WHEN $2::text <> 'payer' THEN NULL
                       WHEN d.payer_type IS NOT NULL AND d.payer_type <> 'person'
                           THEN 'organisation'
                       ELSE 'person' END,
                  CASE WHEN $2::text = 'payer' THEN d.first_name END,
                  CASE WHEN $2::text = 'payer' THEN d.last_name END,
                  CASE WHEN $2::text = 'payer' THEN d.organisation_name END,
                  CASE WHEN $2::text = 'other' THEN 'Nebenweg 2' END,
                  CASE WHEN $2::text = 'other' THEN '10115' END,
                  CASE WHEN $2::text = 'other' THEN 'Berlin' END,
                  CASE WHEN $2::text = 'other' THEN 'DE' END,
                  CASE WHEN $2::text IN ('self', 'other') THEN 'rechnung@example.com' END,
                  CASE WHEN $2::text = 'other' THEN $3::text END,
                  true
           FROM lead_payer_declarations d
           WHERE d.lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(invoice_to)
    .bind(name)
    .execute(pool)
    .await
    .unwrap();
}

const RECIPIENT_SINGLE_SOURCE: &str =
    include_str!("../../../migrations/20261023100000_lead_invoice_recipient_single_source.sql");

/// Section 7 as a request sent before 2026-10-11 left it: on the declaration
/// only, without a row of `lead_invoice_recipients`.
async fn set_old_section_seven(pool: &PgPool, lead_id: Uuid, invoice_to: &str, name: Option<&str>) {
    sqlx::query("DELETE FROM lead_invoice_recipients WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET invoice_to = $2,
               invoice_name = CASE WHEN $2 = 'other' THEN $3 END,
               invoice_street = CASE WHEN $2 = 'other' THEN 'Nebenweg 2' END,
               invoice_zip = CASE WHEN $2 = 'other' THEN '10115' END,
               invoice_city = CASE WHEN $2 = 'other' THEN 'Berlin' END,
               invoice_country = CASE WHEN $2 = 'other' THEN 'DE' END,
               invoice_email = CASE WHEN $2 IN ('self', 'other') THEN 'rechnung@example.com' END
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(invoice_to)
    .bind(name)
    .execute(pool)
    .await
    .unwrap();
}

/// Migration `20261023100000` makes a row of `lead_invoice_recipients` from
/// an older request's section 7, and the invoice chain — which reads section
/// 7 only through that row now — names the same recipient as before:
/// another address its party, "to me" nobody of the declaration, "to the
/// payer" the third party. Until the migration runs, the history columns
/// count for nothing.
#[tokio::test]
async fn an_older_requests_section_seven_names_the_same_recipient_after_the_migration() {
    let Some(fx) = fixture("payer-section-seven-migration").await else {
        return;
    };
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1980-05-05", true).await;
    let lead = seed_converted_declaration(&fx.pool, patient, "third_party").await;
    let mut conn = fx.pool.acquire().await.unwrap();
    for (invoice_to, name, source, contact, row) in [
        (
            "other",
            Some("Beispiel GmbH"),
            "invoice_address",
            Some("Beispiel GmbH"),
            ("third_party", false, Some("Beispiel GmbH")),
        ),
        ("self", None, "none", None, ("self", false, None)),
        (
            "payer",
            None,
            "payer_declaration",
            Some("Viktor Zahler"),
            ("third_party", true, None),
        ),
    ] {
        set_old_section_seven(&fx.pool, lead, invoice_to, name).await;
        // Not read before the migration: no recipient answered, so the
        // declared third party as with "to the payer".
        let before =
            gmed_server::routes::invoices::payer::inherited_invoice_payer(&mut conn, None, patient)
                .await
                .unwrap();
        assert_eq!(before.source, "payer_declaration", "{invoice_to}");
        sqlx::raw_sql(RECIPIENT_SINGLE_SOURCE)
            .execute(&fx.pool)
            .await
            .unwrap();
        let stored: (String, bool, Option<String>, bool) = sqlx::query_as(
            r#"SELECT recipient, recipient_is_payer, legacy_name, from_section_seven
               FROM lead_invoice_recipients WHERE lead_id = $1"#,
        )
        .bind(lead)
        .fetch_one(&fx.pool)
        .await
        .unwrap();
        assert_eq!(
            stored,
            (row.0.to_string(), row.1, row.2.map(str::to_string), true),
            "{invoice_to}"
        );
        let inherited =
            gmed_server::routes::invoices::payer::inherited_invoice_payer(&mut conn, None, patient)
                .await
                .unwrap();
        assert_eq!(inherited.source, source, "{invoice_to}");
        assert_eq!(
            inherited.record.contact_name.as_deref(),
            contact,
            "{invoice_to}"
        );
        if invoice_to == "other" {
            assert_eq!(
                inherited.record.address_street.as_deref(),
                Some("Nebenweg 2")
            );
            assert_eq!(
                inherited.record.contact_email.as_deref(),
                Some("rechnung@example.com")
            );
        }
    }
    // A request that has a row keeps it: the migration runs again without
    // touching it.
    sqlx::query("UPDATE lead_invoice_recipients SET email = 'neu@example.com' WHERE lead_id = $1")
        .bind(lead)
        .execute(&fx.pool)
        .await
        .unwrap();
    sqlx::raw_sql(RECIPIENT_SINGLE_SOURCE)
        .execute(&fx.pool)
        .await
        .unwrap();
    let email: Option<String> =
        sqlx::query_scalar("SELECT email FROM lead_invoice_recipients WHERE lead_id = $1")
            .bind(lead)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(email.as_deref(), Some("neu@example.com"));
}

/// The Kostenübernehmer the declaration itself writes on a lead's order
/// (`sync_order_payers`): Viktor Zahler as a free-text cost bearer.
async fn sync_viktor_on_order(pool: &PgPool, order_id: Uuid) {
    sqlx::query(
        r#"UPDATE orders
           SET payer_contact_name = 'Viktor Zahler',
               payer_contact_email = 'viktor.zahler@example.com',
               payer_contact_relationship = 'Verwandte/r',
               payer_address_street = 'Ringstr. 9', payer_address_zip = '1010',
               payer_address_city = 'Wien', payer_address_country = 'AT',
               payer_role = 'cost_bearer'
           WHERE id = $1"#,
    )
    .bind(order_id)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn the_lead_says_where_the_invoice_goes_and_the_order_keeps_its_cost_bearer() {
    let Some(fx) = fixture("payer-invoice-to").await else {
        return;
    };
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1980-05-05", true).await;
    let patient_name = format!("Kind {} Muster", fx.tag);
    let lead = seed_converted_declaration(&fx.pool, patient, "third_party").await;
    let order = seed_order(&fx.pool, patient, fx.admin_id, &fx.tag).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let mut conn = fx.pool.acquire().await.unwrap();

    // "To another address" under the patient's own name: the invoice goes
    // there as to the party itself — no Kostenübernehmer, no confirmation
    // at release, no Leistungsempfänger line.
    set_invoice_to(&fx.pool, lead, Some("other"), Some(&patient_name)).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    assert_eq!(draft["payer"]["role"], "invoice_address", "{draft}");
    assert_eq!(draft["payer"]["contact_name"], patient_name, "{draft}");
    assert_eq!(draft["recipient"]["kind"], "contact", "{draft}");
    assert_eq!(draft["recipient"]["street"], "Nebenweg 2", "{draft}");
    assert_eq!(draft["recipient"]["email"], "rechnung@example.com");
    assert!(
        draft["recipient"]["service_recipient_name"].is_null(),
        "the party under its own name: {draft}"
    );
    let inherited = gmed_server::routes::invoices::payer::inherited_invoice_payer(
        &mut conn,
        Some(order),
        patient,
    )
    .await
    .unwrap();
    assert_eq!(inherited.source, "invoice_address");
    assert_eq!(
        inherited.record.payer_role.as_deref(),
        Some("invoice_address")
    );
    // The Kostenübernehmer chain still names the declared third party.
    let cost_bearer = gmed_server::routes::invoices::payer::inherited_cost_bearer(
        &mut conn,
        Some(order),
        patient,
    )
    .await
    .unwrap();
    assert_eq!(cost_bearer.source, "payer_declaration");
    assert_eq!(
        cost_bearer.record.contact_name.as_deref(),
        Some("Viktor Zahler")
    );
    assert_eq!(
        cost_bearer.record.payer_role.as_deref(),
        Some("cost_bearer")
    );
    let (status, released) = release(&fx, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{released}");
    let snapshot: Value =
        sqlx::query_scalar("SELECT recipient_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&invoice_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(snapshot["name"], patient_name);
    assert_eq!(snapshot["payer_role"], "invoice_address");
    assert!(snapshot["service_recipient_name"].is_null(), "{snapshot}");
    assert_eq!(snapshot["confirmations"], json!({}), "{snapshot}");

    // Another name at the other address: no confirmation (the lead chose
    // it), and the invoice names the Leistungsempfänger (§ 14 Abs. 4 Nr. 1
    // UStG). But the recipient the lead named is the one who pays (owner
    // 2026-11-10): a third party, released only with the signed
    // Kostenübernahmeerklärung and the identity document — the lead's choice
    // is no exemption. An order of its own: no advance goes beside a final
    // (QA 2026-11-01, X1 N1).
    let order = seed_order(&fx.pool, patient, fx.admin_id, &format!("{}-a", fx.tag)).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    set_invoice_to(&fx.pool, lead, Some("other"), Some("Beispiel GmbH")).await;
    let company = create_draft(&fx.app, &fx.billing, &quote, "advance").await;
    let company_id = company["id"].as_str().unwrap().to_string();
    assert_eq!(
        company["payer"]["contact_name"], "Beispiel GmbH",
        "{company}"
    );
    assert_eq!(
        company["recipient"]["service_recipient_name"], patient_name,
        "{company}"
    );
    let (status, refused) =
        release_unidentified(&fx.app, &fx.billing, &company_id, json!({})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "payer_not_identified", "{refused}");
    assert_eq!(refused["invoice_address_not_party"], true, "{refused}");
    let (status, released) = release(&fx, &fx.billing, &company_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{released}");
    let snapshot: Value =
        sqlx::query_scalar("SELECT recipient_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&company_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(snapshot["name"], "Beispiel GmbH");
    assert_eq!(snapshot["service_recipient_name"], patient_name);
    // A third party reads the type of the service, not the line text or the
    // quote's notes (QA 2026-11-01).
    let (status, pdf) = binary_get(
        &fx.app,
        &format!("/api/v1/invoices/{company_id}/pdf"),
        &fx.billing,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = pdf_extract::extract_text_from_mem(&pdf).unwrap();
    assert!(text.contains("Leistungen der Agentur"), "{text}");
    assert!(!text.contains("payer test"), "{text}");

    // "To me" while a third party pays: the Kostenübernehmer the declaration
    // wrote on the order is skipped, the patient receives the invoice; a note
    // staff added keeps it that way, any other staff edit makes it staff's
    // payer, which wins. A second order of the patient: one active advance
    // and one final invoice per quote.
    let order = seed_order(&fx.pool, patient, fx.admin_id, &format!("{}-b", fx.tag)).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    sync_viktor_on_order(&fx.pool, order).await;
    set_invoice_to(&fx.pool, lead, Some("self"), None).await;
    let inherited = gmed_server::routes::invoices::payer::inherited_invoice_payer(
        &mut conn,
        Some(order),
        patient,
    )
    .await
    .unwrap();
    assert_eq!(inherited.source, "none", "{:?}", inherited.record);
    assert!(!inherited.record.is_set());
    let mine = create_draft(&fx.app, &fx.billing, &quote, "advance").await;
    assert_eq!(mine["recipient"]["kind"], "patient", "{mine}");
    assert_eq!(mine["recipient"]["name"], patient_name, "{mine}");
    sqlx::query("UPDATE orders SET payer_notes = 'Zahlt per Überweisung' WHERE id = $1")
        .bind(order)
        .execute(&fx.pool)
        .await
        .unwrap();
    let inherited = gmed_server::routes::invoices::payer::inherited_invoice_payer(
        &mut conn,
        Some(order),
        patient,
    )
    .await
    .unwrap();
    assert_eq!(inherited.source, "none", "a note is passed through");
    let cost_bearer = gmed_server::routes::invoices::payer::inherited_cost_bearer(
        &mut conn,
        Some(order),
        patient,
    )
    .await
    .unwrap();
    assert_eq!(cost_bearer.source, "order", "the Kostenübernehmer stays");
    assert_eq!(
        cost_bearer.record.contact_name.as_deref(),
        Some("Viktor Zahler")
    );
    sqlx::query("UPDATE orders SET payer_contact_email = 'buchhaltung@example.com' WHERE id = $1")
        .bind(order)
        .execute(&fx.pool)
        .await
        .unwrap();
    let inherited = gmed_server::routes::invoices::payer::inherited_invoice_payer(
        &mut conn,
        Some(order),
        patient,
    )
    .await
    .unwrap();
    assert_eq!(inherited.source, "order", "staff set the payer");
    assert_eq!(
        inherited.record.contact_email.as_deref(),
        Some("buchhaltung@example.com")
    );

    // "To the payer" and no answer: the declared third party as today.
    sync_viktor_on_order(&fx.pool, order).await;
    for invoice_to in [Some("payer"), None] {
        set_invoice_to(&fx.pool, lead, invoice_to, None).await;
        let inherited = gmed_server::routes::invoices::payer::inherited_invoice_payer(
            &mut conn,
            Some(order),
            patient,
        )
        .await
        .unwrap();
        assert_eq!(inherited.source, "order", "{invoice_to:?}");
        assert_eq!(
            inherited.record.contact_name.as_deref(),
            Some("Viktor Zahler")
        );
        let inherited =
            gmed_server::routes::invoices::payer::inherited_invoice_payer(&mut conn, None, patient)
                .await
                .unwrap();
        assert_eq!(inherited.source, "payer_declaration", "{invoice_to:?}");
        assert_eq!(inherited.record.payer_role.as_deref(), Some("cost_bearer"));
    }
    // Another address without a name falls through like "to me".
    set_invoice_to(&fx.pool, lead, Some("other"), None).await;
    let inherited =
        gmed_server::routes::invoices::payer::inherited_invoice_payer(&mut conn, None, patient)
            .await
            .unwrap();
    assert_eq!(inherited.source, "none");

    // Billing may set the role on a draft and on an order.
    let fresh = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let fresh_id = fresh["id"].as_str().unwrap().to_string();
    let (status, body) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &fresh_id,
        json!({
            "payer_contact_name": patient_name,
            "payer_address_street": "Nebenweg 2",
            "payer_address_zip": "10115",
            "payer_address_city": "Berlin",
            "payer_address_country": "DE",
            "payer_role": "invoice_address"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["payer"]["role"], "invoice_address", "{body}");
    assert!(
        body["release_checks"]["warnings"]
            .as_array()
            .is_none_or(|warnings| warnings
                .iter()
                .all(|warning| warning["code"] != "recipient_not_contracting_party")),
        "{body}"
    );
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/orders/{order}/payer"),
        &fx.manager,
        Some(json!({
            "payer_contact_name": "Beispiel GmbH",
            "payer_address_street": "Industriestraße 9",
            "payer_address_zip": "50667",
            "payer_address_city": "Köln",
            "payer_address_country": "DE",
            "payer_role": "invoice_address"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let role: Option<String> = sqlx::query_scalar("SELECT payer_role FROM orders WHERE id = $1")
        .bind(order)
        .fetch_one(&fx.pool)
        .await
        .unwrap();
    assert_eq!(role.as_deref(), Some("invoice_address"));
}

async fn binary_get(app: &axum::Router, path: &str, bearer: &str) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method("GET")
        .uri(path)
        .header("Authorization", bearer)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 32 * 1024 * 1024)
        .await
        .unwrap();
    (status, bytes.to_vec())
}

/// The issuer data an e-invoice needs: name, country and a tax number.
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

/// The buyer of the e-invoice of `invoice_id`.
async fn einvoice_buyer(fx: &Fixture, invoice_id: &str) -> String {
    let (status, xml) = binary_get(
        &fx.app,
        &format!("/api/v1/invoices/{invoice_id}/zugferd.xml"),
        &fx.billing,
    )
    .await;
    let xml = String::from_utf8(xml).unwrap();
    assert_eq!(status, StatusCode::OK, "{xml}");
    // A draft's live XML has no invoice number yet: not an e-invoice.
    if !xml.contains("<rsm:ExchangedDocument><ram:ID></ram:ID>") {
        support::export_einvoice_sample(&format!("payer-{invoice_id}.xml"), xml.as_bytes());
    }
    xml.split("<ram:BuyerTradeParty>")
        .nth(1)
        .and_then(|rest| rest.split("</ram:BuyerTradeParty>").next())
        .unwrap()
        .to_string()
}

/// Section 7 reaches the invoice: the e-mail for invoices and the USt-IdNr.
/// and Steuernummer staff added go with the recipient the lead named — on
/// the draft, frozen at release, in the e-invoice buyer (BT-48, BT-49) and
/// under the address of the printed invoice — and with nobody else.
#[tokio::test]
async fn the_declared_invoice_email_and_tax_numbers_reach_the_invoice() {
    let Some(fx) = fixture("payer-invoice-tax").await else {
        return;
    };
    seed_agency_invoice_settings(&fx.pool, fx.admin_id).await;
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1980-05-05", true).await;
    sqlx::query("UPDATE patients SET email = 'kind.muster@example.com' WHERE id = $1")
        .bind(patient)
        .execute(&fx.pool)
        .await
        .unwrap();
    let lead = seed_converted_declaration(&fx.pool, patient, "third_party").await;
    let set_tax_numbers = |vat_id: &'static str, tax_number: &'static str| {
        let pool = fx.pool.clone();
        async move {
            sqlx::query(
                r#"UPDATE lead_payer_declarations
                   SET invoice_vat_id = $2, invoice_tax_number = $3 WHERE lead_id = $1"#,
            )
            .bind(lead)
            .bind(vat_id)
            .bind(tax_number)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    let new_quote = |suffix: &'static str| {
        let (app, pool, manager) = (fx.app.clone(), fx.pool.clone(), fx.manager.clone());
        let (admin_id, tag) = (fx.admin_id, format!("{}-{suffix}", fx.tag));
        async move {
            let order = seed_order(&pool, patient, admin_id, &tag).await;
            create_quote(&app, &manager, order).await
        }
    };

    // "To another address": Beispiel GmbH receives the invoice with the
    // e-mail for invoices, its USt-IdNr. and Steuernummer.
    set_invoice_to(&fx.pool, lead, Some("other"), Some("Beispiel GmbH")).await;
    set_tax_numbers("DE 987 654 321", "214/5678/9012").await;
    let quote = new_quote("a").await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    assert_eq!(draft["recipient"]["name"], "Beispiel GmbH", "{draft}");
    assert_eq!(draft["recipient"]["email"], "rechnung@example.com");
    assert_eq!(draft["recipient"]["vat_id"], "DE 987 654 321", "{draft}");
    assert_eq!(draft["recipient"]["tax_number"], "214/5678/9012");
    // Billing corrects the e-mail of the same party: it stays, the tax
    // numbers still belong to that party.
    let (status, corrected) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        json!({
            "payer_contact_name": "Beispiel GmbH",
            "payer_contact_email": "buchhaltung@example.com",
            "payer_address_street": "Nebenweg 2",
            "payer_address_zip": "10115",
            "payer_address_city": "Berlin",
            "payer_address_country": "DE",
            "payer_role": "invoice_address"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{corrected}");
    assert_eq!(corrected["recipient"]["email"], "buchhaltung@example.com");
    assert_eq!(corrected["recipient"]["vat_id"], "DE 987 654 321");
    let (status, released) = release(&fx, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{released}");
    let snapshot: Value =
        sqlx::query_scalar("SELECT recipient_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&invoice_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(snapshot["name"], "Beispiel GmbH", "{snapshot}");
    assert_eq!(snapshot["email"], "buchhaltung@example.com");
    assert_eq!(snapshot["vat_id"], "DE 987 654 321");
    assert_eq!(snapshot["tax_number"], "214/5678/9012");
    // The e-invoice buyer: e-mail (BT-49) and VAT id (BT-48) in the
    // standard's form; EN 16931 has no buyer tax number.
    let buyer = einvoice_buyer(&fx, &invoice_id).await;
    assert!(
        buyer.contains("<ram:Name>Beispiel GmbH</ram:Name>"),
        "{buyer}"
    );
    assert!(
        buyer.contains(r#"<ram:URIID schemeID="EM">buchhaltung@example.com</ram:URIID>"#),
        "{buyer}"
    );
    assert!(
        buyer.contains(r#"<ram:ID schemeID="VA">DE987654321</ram:ID>"#),
        "{buyer}"
    );
    assert!(!buyer.contains("214/5678/9012"), "{buyer}");
    // The printed invoice names the USt-IdNr. under the address.
    let (status, pdf) = binary_get(
        &fx.app,
        &format!("/api/v1/invoices/{invoice_id}/pdf"),
        &fx.billing,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = pdf_extract::extract_text_from_mem(&pdf).unwrap();
    assert!(text.contains("USt-IdNr.: DE 987 654 321"), "{text}");
    // A later change of the declaration leaves the issued invoice alone.
    set_tax_numbers("DE111111111", "999/9999/9999").await;
    let (status, issued) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &fx.billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{issued}");
    assert_eq!(issued["recipient"]["frozen"], true, "{issued}");
    assert_eq!(issued["recipient"]["vat_id"], "DE 987 654 321");
    assert!(
        einvoice_buyer(&fx, &invoice_id)
            .await
            .contains("DE987654321")
    );
    set_tax_numbers("DE 987 654 321", "214/5678/9012").await;

    // "To me" while Viktor pays: the patient receives the invoice at the
    // e-mail for invoices instead of the own one, with the tax numbers.
    set_invoice_to(&fx.pool, lead, Some("self"), None).await;
    let quote = new_quote("b").await;
    let mine = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let mine_id = mine["id"].as_str().unwrap().to_string();
    assert_eq!(mine["recipient"]["kind"], "patient", "{mine}");
    assert_eq!(mine["recipient"]["email"], "rechnung@example.com", "{mine}");
    assert_eq!(mine["recipient"]["vat_id"], "DE 987 654 321");
    // A payer billing chooses instead gets none of it.
    let (status, other) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &mine_id,
        json!({
            "payer_contact_name": "Ivan Zahler",
            "payer_contact_email": "ivan.zahler@example.com",
            "payer_address_street": "Kyivska 5",
            "payer_address_zip": "01001",
            "payer_address_city": "Kyiv",
            "payer_address_country": "UA",
            "payer_role": "cost_bearer"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    assert_eq!(other["recipient"]["email"], "ivan.zahler@example.com");
    assert!(other["recipient"]["vat_id"].is_null(), "{other}");
    assert!(other["recipient"]["tax_number"].is_null(), "{other}");
    let (draft_xml_status, _) = binary_get(
        &fx.app,
        &format!("/api/v1/invoices/{mine_id}/zugferd.xml"),
        &fx.billing,
    )
    .await;
    assert_eq!(draft_xml_status, StatusCode::CONFLICT);
    let (status, released_mine) = release(
        &fx,
        &fx.billing,
        &mine_id,
        json!({ "confirmations": { "different_recipient": true } }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released_mine}");
    let buyer = einvoice_buyer(&fx, &mine_id).await;
    assert!(!buyer.contains("SpecifiedTaxRegistration"), "{buyer}");

    // "To the payer": Viktor's own e-mail, the tax numbers are his.
    set_invoice_to(&fx.pool, lead, Some("payer"), None).await;
    let quote = new_quote("c").await;
    let viktor = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    assert_eq!(viktor["recipient"]["name"], "Viktor Zahler", "{viktor}");
    assert_eq!(viktor["recipient"]["email"], "viktor.zahler@example.com");
    assert_eq!(viktor["recipient"]["vat_id"], "DE 987 654 321");

    // A minor, "to me": the parents receive the invoice at the e-mail for
    // invoices instead of the relation's own.
    let child_tag = format!("{}-kid", fx.tag);
    let child = seed_patient(&fx.pool, fx.admin_id, &child_tag, "2016-03-04", true).await;
    seed_relation(&fx.pool, child, "Erika Muster", "parent", None, true).await;
    let child_lead = seed_converted_declaration(&fx.pool, child, "self").await;
    set_invoice_to(&fx.pool, child_lead, Some("self"), None).await;
    sqlx::query(
        "UPDATE lead_invoice_recipients SET email = 'eltern.rechnung@example.com' WHERE lead_id = $1",
    )
    .bind(child_lead)
    .execute(&fx.pool)
    .await
    .unwrap();
    let child_order = seed_order(&fx.pool, child, fx.admin_id, &child_tag).await;
    let child_quote = create_quote(&fx.app, &fx.manager, child_order).await;
    let parents = create_draft(&fx.app, &fx.billing, &child_quote, "final").await;
    assert_eq!(parents["recipient"]["kind"], "relation", "{parents}");
    assert_eq!(parents["recipient"]["name"], "Erika Muster");
    assert_eq!(
        parents["recipient"]["email"], "eltern.rechnung@example.com",
        "{parents}"
    );
    assert!(parents["recipient"]["vat_id"].is_null());
}

#[tokio::test]
async fn framework_contract_party_choice_is_followed_by_its_orders() {
    let Some(fx) = fixture("payer-contract").await else {
        return;
    };
    let child = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "2015-06-06", true).await;
    let mother = seed_relation(&fx.pool, child, "Erika Muster", "parent", None, true).await;
    let contract_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO framework_contracts (patient_id, contract_number, status, created_by)
           VALUES ($1, $2, 'draft', $3) RETURNING id"#,
    )
    .bind(child)
    .bind(format!("FC-{}", fx.tag))
    .bind(fx.admin_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    let order = seed_order(&fx.pool, child, fx.admin_id, &fx.tag).await;
    sqlx::query("UPDATE orders SET contract_id = $2 WHERE id = $1")
        .bind(order)
        .bind(contract_id)
        .execute(&fx.pool)
        .await
        .unwrap();

    // A relation of another patient cannot represent this child.
    let stranger = seed_patient(
        &fx.pool,
        fx.admin_id,
        &format!("{}-x", fx.tag),
        "1970-01-01",
        true,
    )
    .await;
    let foreign = seed_relation(&fx.pool, stranger, "Fremd", "parent", None, true).await;
    let (status, _) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/contracting-party"),
        &fx.manager,
        Some(json!({ "contracting_party": "patient_represented", "contracting_relation_ids": [foreign] })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/contracting-party"),
        &fx.manager,
        Some(json!({ "contracting_party": "patient_represented", "contracting_relation_ids": [mother] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["contracting_party"]["kind"], "patient_represented");
    let (status, party) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/orders/{order}/contracting-party"),
        &fx.manager,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(party["contracting_party"]["kind"], "patient_represented");
    assert_eq!(party["contracting_party"]["explicit"], true);
    // The child is the party: the invoice goes to the child (confirmed) and
    // names no other Leistungsempfänger.
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    assert_eq!(draft["recipient"]["kind"], "patient");
    let audited: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'set_framework_contract_party' AND entity_id = $1",
    )
    .bind(contract_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
}

#[tokio::test]
async fn head_order_payer_of_another_patient_reaches_the_child_invoice_whole() {
    let Some(fx) = fixture("payer-head").await else {
        return;
    };
    let father = seed_patient(
        &fx.pool,
        fx.admin_id,
        &format!("{}-f", fx.tag),
        "1975-02-02",
        true,
    )
    .await;
    let child = seed_patient(
        &fx.pool,
        fx.admin_id,
        &format!("{}-c", fx.tag),
        "1990-01-01",
        true,
    )
    .await;
    let mother_patient = seed_patient(
        &fx.pool,
        fx.admin_id,
        &format!("{}-m", fx.tag),
        "1976-03-03",
        true,
    )
    .await;
    // The payer is a relation of the father's record pointing to the mother's.
    let relation = seed_relation(
        &fx.pool,
        father,
        "Mutter",
        "spouse",
        Some(mother_patient),
        false,
    )
    .await;
    let head = seed_order(&fx.pool, father, fx.admin_id, &format!("{}-h", fx.tag)).await;
    let sub = seed_order(&fx.pool, child, fx.admin_id, &format!("{}-s", fx.tag)).await;
    sqlx::query("UPDATE orders SET order_role = 'main', payer_patient_relation_id = $2, payer_role = 'cost_bearer' WHERE id = $1")
        .bind(head)
        .bind(relation)
        .execute(&fx.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE orders SET order_role = 'sub', head_order_id = $2, payer_contact_name = 'Sub contact' WHERE id = $1")
        .bind(sub)
        .bind(head)
        .execute(&fx.pool)
        .await
        .unwrap();

    let quote = create_quote(&fx.app, &fx.manager, sub).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    // The head's payer as a whole: the mother's patient record, not mixed
    // with the sub-order's contact name.
    assert_eq!(draft["payer"]["patient_id"], mother_patient.to_string());
    assert_eq!(draft["payer"]["patient_relation_id"], Value::Null);
    assert_eq!(draft["payer"]["contact_name"], Value::Null);
    assert_eq!(draft["payer"]["role"], "cost_bearer");
    assert_eq!(
        draft["recipient"]["name"],
        format!("Kind {}-m Muster", fx.tag)
    );
    assert_eq!(draft["recipient"]["street"], "Hauptstraße 1");
}

#[tokio::test]
async fn recipient_other_than_the_party_and_advance_mismatch_need_confirmation() {
    let Some(fx) = fixture("payer-party").await else {
        return;
    };
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1980-05-05", true).await;
    let order = seed_order(&fx.pool, patient, fx.admin_id, &fx.tag).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;

    // The advance goes to the patient.
    let advance = create_draft(&fx.app, &fx.billing, &quote, "advance").await;
    let (status, body) =
        release(&fx, &fx.billing, advance["id"].as_str().unwrap(), json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The database clock steps back before the final invoice is released
    // (seen once under CI load: the advance stayed unsettled). The release
    // order, not `issued_at`, decides that the advance came first.
    // Released invoices are immutable under `invoices_release_guard`, so this
    // test injects the simulated clock skew in replica mode.
    let mut skew_tx = fx.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *skew_tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE invoices SET issued_at = issued_at + interval '30 seconds' WHERE id = $1::uuid",
    )
    .bind(advance["id"].as_str().unwrap())
    .execute(&mut *skew_tx)
    .await
    .unwrap();
    skew_tx.commit().await.unwrap();

    // The final invoice goes to a contact who is not the contracting party.
    let final_invoice = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let invoice_id = final_invoice["id"].as_str().unwrap().to_string();
    let payer = json!({
        "payer_contact_name": "Firma Zahlt GmbH",
        "payer_address_street": "Industriestraße 9",
        "payer_address_zip": "50667",
        "payer_address_city": "Köln",
        "payer_address_country": "Deutschland"
    });
    let (status, _) = set_invoice_payer(&fx.app, &fx.billing, &invoice_id, payer.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = release(&fx, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "recipient_not_contracting_party");

    // Marked as Kostenübernehmer, the advance of another recipient remains.
    let mut cost_bearer = payer.clone();
    cost_bearer["payer_role"] = json!("cost_bearer");
    let (status, _) = set_invoice_payer(&fx.app, &fx.billing, &invoice_id, cost_bearer).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = release(&fx, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "advance_recipient_mismatch");
    let (status, body) = release(
        &fx,
        &fx.billing,
        &invoice_id,
        json!({ "confirm_advance_recipient_mismatch": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let snapshot: Value =
        sqlx::query_scalar("SELECT recipient_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&invoice_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(snapshot["name"], "Firma Zahlt GmbH");
    assert!(snapshot["service_recipient_name"].is_string());
    assert_eq!(
        snapshot["confirmations"]["advance_recipient_mismatch"]["advance_invoice_numbers"],
        json!([advance_number(&fx.pool, advance["id"].as_str().unwrap()).await])
    );
    // Each release takes the next value of the release order.
    let sequences: Vec<Option<i64>> = sqlx::query_scalar(
        "SELECT release_sequence FROM invoices WHERE id = ANY($1::uuid[]) ORDER BY invoice_type",
    )
    .bind(vec![
        advance["id"].as_str().unwrap().to_string(),
        invoice_id.clone(),
    ])
    .fetch_all(&fx.pool)
    .await
    .unwrap();
    assert!(
        matches!(sequences.as_slice(), [Some(advance), Some(last)] if advance < last),
        "{sequences:?}"
    );

    // The statement can be narrowed to the paying company.
    let (status, statement) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/patients/{patient}/account-statement"),
        &fx.billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{statement}");
    let identity = statement["available_recipients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|recipient| recipient["name"] == "Firma Zahlt GmbH")
        .and_then(|recipient| recipient["identity"].as_str())
        .unwrap()
        .to_string();
    let (status, narrowed) = json_request(
        &fx.app,
        "GET",
        &format!(
            "/api/v1/patients/{patient}/account-statement?payer={}",
            identity.replace(' ', "%20").replace(':', "%3A")
        ),
        &fx.billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{narrowed}");
    let invoice_items = narrowed["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "invoice" || item["kind"] == "prepayment")
        .collect::<Vec<_>>();
    assert_eq!(invoice_items.len(), 1, "{narrowed}");
    assert_eq!(invoice_items[0]["recipient_name"], "Firma Zahlt GmbH");

    // The confirmed advance of the patient is billed by the company's final
    // invoice: its request is closed, the patient is not asked again.
    let (_, patient_advance) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/invoices/{}", advance["id"].as_str().unwrap()),
        &fx.billing,
        None,
    )
    .await;
    assert_eq!(patient_advance["balance_due"], "0", "{patient_advance}");
    assert_eq!(patient_advance["display_status"], "credited");
}

/// The number an invoice got at its release.
async fn advance_number(pool: &PgPool, invoice_id: &str) -> String {
    sqlx::query_scalar("SELECT invoice_number FROM invoices WHERE id = $1::uuid")
        .bind(invoice_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn pay(app: &axum::Router, auth: &str, invoice_id: &str, amount: &str) -> Value {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/payments"),
        auth,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": amount,
            "payment_method": "bank_transfer",
            "payment_reference": format!("PAY-{invoice_id}"),
            "received_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

/// QA D-57: the confirmation of an advance of another recipient covers the
/// advance invoices it names, never advances issued later. Money of one
/// debtor (Mia Muster) never settles the invoice of another (Beispiel GmbH);
/// her own final invoice deducts it and closes the unpaid rest.
#[tokio::test]
async fn confirmed_advance_mismatch_covers_only_the_named_advances() {
    let Some(fx) = fixture("payer-advance-pair").await else {
        return;
    };
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1980-05-05", true).await;
    let order = seed_order(&fx.pool, patient, fx.admin_id, &fx.tag).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let company = json!({
        "payer_contact_name": "Beispiel GmbH",
        "payer_address_street": "Musterweg 1",
        "payer_address_zip": "10115",
        "payer_address_city": "Berlin",
        "payer_address_country": "DE",
        "payer_role": "cost_bearer"
    });
    let mia = json!({
        "payer_contact_name": "Mia Muster",
        "payer_address_street": "Musterweg 3",
        "payer_address_zip": "10115",
        "payer_address_city": "Berlin",
        "payer_address_country": "DE",
        "payer_role": "cost_bearer"
    });

    // The patient's advance, then the company's final invoice (confirmed).
    let patient_advance = create_draft(&fx.app, &fx.billing, &quote, "advance").await;
    let patient_advance_id = patient_advance["id"].as_str().unwrap().to_string();
    let (status, body) = release(&fx, &fx.billing, &patient_advance_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let company_final = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let company_final_id = company_final["id"].as_str().unwrap().to_string();
    let (status, _) =
        set_invoice_payer(&fx.app, &fx.billing, &company_final_id, company.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = release(
        &fx,
        &fx.billing,
        &company_final_id,
        json!({ "confirm_advance_recipient_mismatch": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["prepayment_applied_amount"], "0", "{body}");

    // A new service, a new quote and an advance to Mia, half paid.
    sqlx::query(
        r#"INSERT INTO order_leistungen (order_id, description, quantity, unit_price, vat_rate, status)
           VALUES ($1, 'Anpassung', 1, 100, 19, 'approved')"#,
    )
    .bind(order)
    .execute(&fx.pool)
    .await
    .unwrap();
    let second_quote = create_quote(&fx.app, &fx.manager, order).await;
    let mia_advance = create_draft(&fx.app, &fx.billing, &second_quote, "advance").await;
    let mia_advance_id = mia_advance["id"].as_str().unwrap().to_string();
    let (status, _) = set_invoice_payer(&fx.app, &fx.billing, &mia_advance_id, mia.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = release(&fx, &fx.billing, &mia_advance_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total_gross"], "119", "{body}");
    pay(&fx.app, &fx.billing, &mia_advance_id, "50").await;

    // The company's final invoice does not take Mia's money.
    let (_, company_detail) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/invoices/{company_final_id}"),
        &fx.billing,
        None,
    )
    .await;
    assert_eq!(
        company_detail["prepayment_applied_amount"], "0",
        "{company_detail}"
    );
    // Owner decision 2026-11-12: another person's advance is not offered and
    // is refused by hand, also with the old confirmation flag.
    let offered = company_detail["available_prepayments"].as_array().unwrap();
    assert!(
        offered
            .iter()
            .all(|advance| advance["invoice_id"] != mia_advance_id),
        "{company_detail}"
    );
    for confirm in [false, true] {
        let (status, refused) = json_request(
            &fx.app,
            "POST",
            &format!("/api/v1/invoices/{company_final_id}/prepayment-allocations"),
            &fx.billing,
            Some(json!({
                "request_id": Uuid::new_v4(),
                "advance_invoice_id": mia_advance_id,
                "amount_gross": "10",
                "confirm_recipient_mismatch": confirm,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        assert_eq!(refused["error"], "prepayment_other_person");
        assert_eq!(refused["target_recipient_name"], "Beispiel GmbH");
        assert_eq!(refused["advance_recipient_name"], "Mia Muster");
    }
    let allocated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM invoice_prepayment_allocations WHERE advance_invoice_id = $1",
    )
    .bind(Uuid::parse_str(&mia_advance_id).unwrap())
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    assert_eq!(allocated, 0);

    // Mia's own final invoice deducts her 50 and closes the unpaid 69.
    let mia_final = create_draft(&fx.app, &fx.billing, &second_quote, "final").await;
    let mia_final_id = mia_final["id"].as_str().unwrap().to_string();
    let (status, _) = set_invoice_payer(&fx.app, &fx.billing, &mia_final_id, mia).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = release(
        &fx,
        &fx.billing,
        &mia_final_id,
        json!({ "confirm_advance_recipient_mismatch": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["prepayment_applied_amount"], "50", "{body}");
    assert_eq!(body["balance_due"], "69", "{body}");
    let (_, mia_advance_detail) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/invoices/{mia_advance_id}"),
        &fx.billing,
        None,
    )
    .await;
    assert_eq!(
        mia_advance_detail["credited_amount"], "69",
        "{mia_advance_detail}"
    );
    assert_eq!(mia_advance_detail["balance_due"], "0");
    assert_eq!(mia_advance_detail["status"], "paid");
    assert_eq!(
        mia_advance_detail["advance_settlement"]["final_invoice_id"],
        mia_final_id
    );
}

/// QA D2-02 / D2-03: the payment of an advance is credited only into a final
/// invoice that settles it (same quote, released after it, same recipient or
/// confirmed by number), never into an earlier final invoice of another
/// quote. The confirmation of another recipient names exactly the open
/// advances of its own quote, with recipient and amounts.
#[tokio::test]
async fn a_paid_advance_reaches_only_the_final_invoice_of_its_own_quote() {
    let Some(fx) = fixture("payer-advance-quote").await else {
        return;
    };
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1980-05-05", true).await;
    let order = seed_order(&fx.pool, patient, fx.admin_id, &fx.tag).await;
    let first_quote = create_quote(&fx.app, &fx.manager, order).await;

    // Quote 1: advance (paid 50 of 119), then its final invoice (69 open).
    let first_advance = create_draft(&fx.app, &fx.billing, &first_quote, "advance").await;
    let first_advance_id = first_advance["id"].as_str().unwrap().to_string();
    let (status, body) = release(&fx, &fx.billing, &first_advance_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    pay(&fx.app, &fx.billing, &first_advance_id, "50").await;
    let first_final = create_draft(&fx.app, &fx.billing, &first_quote, "final").await;
    let first_final_id = first_final["id"].as_str().unwrap().to_string();
    let (status, body) = release(&fx, &fx.billing, &first_final_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["prepayment_applied_amount"], "50", "{body}");
    assert_eq!(body["balance_due"], "69", "{body}");

    // Quote 2 for a new service: an advance released and paid after the
    // first final invoice.
    sqlx::query(
        r#"INSERT INTO order_leistungen (order_id, description, quantity, unit_price, vat_rate, status)
           VALUES ($1, 'Flughafentransfer', 1, 180, 19, 'approved')"#,
    )
    .bind(order)
    .execute(&fx.pool)
    .await
    .unwrap();
    let second_quote = create_quote(&fx.app, &fx.manager, order).await;
    let second_advance = create_draft(&fx.app, &fx.billing, &second_quote, "advance").await;
    let second_advance_id = second_advance["id"].as_str().unwrap().to_string();
    let (status, body) = release(&fx, &fx.billing, &second_advance_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total_gross"], "214.2", "{body}");
    let second_number = advance_number(&fx.pool, &second_advance_id).await;
    pay(&fx.app, &fx.billing, &second_advance_id, "214.20").await;

    // The earlier final invoice of quote 1 does not take that money.
    let (_, first_final_detail) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/invoices/{first_final_id}"),
        &fx.billing,
        None,
    )
    .await;
    assert_eq!(
        first_final_detail["prepayment_applied_amount"], "50",
        "{first_final_detail}"
    );
    assert_eq!(first_final_detail["balance_due"], "69");
    let applied_elsewhere: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM invoice_prepayment_allocations WHERE advance_invoice_id = $1::uuid",
    )
    .bind(&second_advance_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    assert_eq!(applied_elsewhere, 0, "QA D2-02");

    // The final invoice of quote 2 goes to a company: the confirmation names
    // only the open advance of quote 2, with recipient and amounts.
    let second_final = create_draft(&fx.app, &fx.billing, &second_quote, "final").await;
    let second_final_id = second_final["id"].as_str().unwrap().to_string();
    let (status, _) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &second_final_id,
        json!({
            "payer_contact_name": "Beispiel GmbH",
            "payer_address_street": "Musterweg 1",
            "payer_address_zip": "10115",
            "payer_address_city": "Berlin",
            "payer_address_country": "DE",
            "payer_role": "cost_bearer"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, refused) = release(&fx, &fx.billing, &second_final_id, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "advance_recipient_mismatch");
    assert_eq!(
        refused["details"]["advance_invoice_numbers"],
        json!([second_number]),
        "QA D2-03: only the open advance of this quote"
    );
    let named = &refused["details"]["advances"][0];
    assert_eq!(named["invoice_number"], second_number.as_str(), "{refused}");
    assert_eq!(named["paid_gross"], "214.2", "{refused}");
    // Fully paid: nothing is open on the advance (it is only not deducted yet).
    assert_eq!(named["open_gross"], "0", "{refused}");
    assert!(named["recipient_name"].is_string(), "{refused}");
    let (status, released) = release(
        &fx,
        &fx.billing,
        &second_final_id,
        json!({ "confirm_advance_recipient_mismatch": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released}");
    assert_eq!(
        released["prepayment_applied_amount"], "214.2",
        "the confirmed final deducts the advance of its own quote"
    );
    assert_eq!(released["balance_due"], "0", "{released}");
    let snapshot: Value =
        sqlx::query_scalar("SELECT recipient_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&second_final_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert_eq!(
        snapshot["confirmations"]["advance_recipient_mismatch"]["advance_invoice_numbers"],
        json!([second_number])
    );
    let (_, second_advance_detail) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/invoices/{second_advance_id}"),
        &fx.billing,
        None,
    )
    .await;
    assert_eq!(
        second_advance_detail["advance_settlement"]["final_invoice_id"], second_final_id,
        "{second_advance_detail}"
    );
    assert_eq!(
        second_advance_detail["advance_settlement"]["applied_amount"],
        "214.2"
    );
}

#[tokio::test]
async fn payer_changes_are_audited_with_old_and_new_values_in_the_transaction() {
    let Some(fx) = fixture("payer-audit").await else {
        return;
    };
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1980-05-05", true).await;
    let order = seed_order(&fx.pool, patient, fx.admin_id, &fx.tag).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    let (status, _) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        json!({ "payer_contact_name": "Erste Zahlerin" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        json!({ "payer_contact_name": "Zweiter Zahler" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = sqlx::query(
        r#"SELECT old_value, new_value FROM audit_log
           WHERE entity_type = 'invoice' AND entity_id = $1::uuid AND action = 'payer_assigned'
           ORDER BY created_at DESC LIMIT 1"#,
    )
    .bind(&invoice_id)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    let old: Value = row.try_get("old_value").unwrap();
    let new: Value = row.try_get("new_value").unwrap();
    assert_eq!(old["payer_contact_name"], "Erste Zahlerin");
    assert_eq!(new["payer_contact_name"], "Zweiter Zahler");

    // Order payer: capability-gated (interpreters may not) and audited too.
    let interpreter_id = seed_user(&fx.pool, &fx.tag, "interpreter").await;
    let (status, _) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/orders/{order}/payer"),
        &bearer(interpreter_id, "interpreter"),
        Some(json!({ "payer_contact_name": "Nope" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body) = json_request(
        &fx.app,
        "POST",
        &format!("/api/v1/orders/{order}/payer"),
        &fx.billing,
        Some(json!({
            "payer_contact_name": "Zahler",
            "payer_address_street": "Weg 1",
            "payer_address_zip": "12345",
            "payer_address_city": "Bonn",
            "payer_address_country": "Deutschland",
            "payer_role": "cost_bearer"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let audited: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM audit_log
           WHERE entity_type = 'order' AND entity_id = $1 AND action = 'set_order_payer'
             AND new_value ->> 'payer_address_city' = 'Bonn'"#,
    )
    .bind(order)
    .fetch_one(&fx.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
}

/// Owner 2026-11-04 («да»): a third party named on the patient's side after
/// the conversion — here a cost bearer on the invoice — is identified before
/// an invoice is addressed to them: the signed Kostenübernahmeerklärung of
/// the order and the payer's identity document, both after the payer was set.
#[tokio::test]
async fn a_third_party_added_after_the_conversion_is_identified_before_the_release() {
    let Some(fx) = fixture("payer-later").await else {
        return;
    };
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1990-02-03", true).await;
    let order = seed_order(&fx.pool, patient, fx.admin_id, &fx.tag).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    let (status, body) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        json!({
            "payer_contact_name": "Heinz Dornbusch",
            "payer_role": "cost_bearer",
            "payer_address_street": "Am Hang 4",
            "payer_address_zip": "10115",
            "payer_address_city": "Berlin",
            "payer_address_country": "DE",
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, refused) =
        release_unidentified(&fx.app, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "payer_not_identified", "{refused}");
    assert_eq!(
        refused["missing"],
        json!(["cost_coverage_signed", "payer_identity_document"]),
        "{refused}"
    );
    let (_, detail) = json_request(
        &fx.app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &fx.billing,
        None,
    )
    .await;
    assert!(
        detail["release_checks"]["warnings"]
            .as_array()
            .is_some_and(|warnings| warnings
                .iter()
                .any(|warning| warning["code"] == "payer_not_identified")),
        "{detail}"
    );
    let (status, released) = release(&fx, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{released}");
}

/// Owner 2026-11-10 (QA D-02): "invoice address" is the contracting party at
/// another address. Billing may not turn a refused third party into an
/// "invoice address" to skip the Kostenübernahmeerklärung and the identity
/// document: under another name the release stays refused. Under the
/// party's own name it goes through without those papers.
#[tokio::test]
async fn an_invoice_address_under_another_name_is_a_third_party() {
    let Some(fx) = fixture("payer-address-name").await else {
        return;
    };
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1990-02-03", true).await;
    let patient_name = format!("Kind {} Muster", fx.tag);
    let order = seed_order(&fx.pool, patient, fx.admin_id, &fx.tag).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;
    let draft = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let invoice_id = draft["id"].as_str().unwrap().to_string();
    let payer = |name: &str, role: &str| {
        json!({
            "payer_contact_name": name,
            "payer_role": role,
            "payer_address_street": "Musterweg 5",
            "payer_address_zip": "80331",
            "payer_address_city": "München",
            "payer_address_country": "DE",
        })
    };
    let has_warning = |detail: &Value| {
        detail["release_checks"]["warnings"]
            .as_array()
            .and_then(|warnings| {
                warnings
                    .iter()
                    .find(|warning| warning["code"] == "payer_not_identified")
                    .cloned()
            })
    };

    // A company as third-party payer: refused, as before.
    let (status, body) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        payer("Zahlmeister Testfirma GmbH", "cost_bearer"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, refused) =
        release_unidentified(&fx.app, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "payer_not_identified", "{refused}");
    assert_eq!(refused["invoice_address_not_party"], false, "{refused}");

    // The same company as "invoice address": still refused, with the same
    // code and the same missing papers; the page learns why.
    let (status, body) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        payer("Zahlmeister Testfirma GmbH", "invoice_address"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let warning = has_warning(&body).unwrap_or_else(|| panic!("no warning: {body}"));
    assert_eq!(warning["invoice_address_not_party"], true, "{warning}");
    assert_eq!(warning["contracting_party_name"], patient_name, "{warning}");
    let (status, refused) =
        release_unidentified(&fx.app, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "payer_not_identified", "{refused}");
    assert_eq!(
        refused["missing"],
        json!(["cost_coverage_signed", "payer_identity_document"]),
        "{refused}"
    );
    assert_eq!(refused["invoice_address_not_party"], true, "{refused}");
    let still_draft: bool =
        sqlx::query_scalar("SELECT released_at IS NULL FROM invoices WHERE id = $1::uuid")
            .bind(&invoice_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    assert!(still_draft, "the draft stays a draft");

    // «Recipient is the contracting party» over the same foreign name is no
    // way round either (owner 2026-11-10): no relation of the patient and no
    // representative of a lead carries that name, so it is a third party —
    // refused before any confirmation is asked.
    let (status, body) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        payer("Zahlmeister Testfirma GmbH", "contracting_party"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(has_warning(&body).is_some(), "{body}");
    let (status, refused) = release_unidentified(
        &fx.app,
        &fx.billing,
        &invoice_id,
        json!({ "confirm_recipient_not_party": true }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "payer_not_identified", "{refused}");

    // The contracting party's own name at the other address (case and
    // spaces aside): no third party, released without those papers.
    let (status, body) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &invoice_id,
        payer(
            &format!("  {}  ", patient_name.to_uppercase()),
            "invoice_address",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(has_warning(&body).is_none(), "{body}");
    let (status, released) =
        release_unidentified(&fx.app, &fx.billing, &invoice_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{released}");
}

/// Verification 2026-11-10 (N-1): the advance went to the patient, the final
/// invoice goes to the patient under the own name at another address. That is
/// the same recipient: no `advance_recipient_mismatch` question, and the paid
/// advance is deducted as for any final invoice of the same person.
#[tokio::test]
async fn the_same_person_at_another_address_is_the_same_advance_recipient() {
    let Some(fx) = fixture("payer-same-person").await else {
        return;
    };
    let patient = seed_patient(&fx.pool, fx.admin_id, &fx.tag, "1990-02-03", true).await;
    let patient_name = format!("Kind {} Muster", fx.tag);
    let order = seed_order(&fx.pool, patient, fx.admin_id, &fx.tag).await;
    let quote = create_quote(&fx.app, &fx.manager, order).await;

    let advance = create_draft(&fx.app, &fx.billing, &quote, "advance").await;
    let advance_id = advance["id"].as_str().unwrap().to_string();
    let (status, body) = release(&fx, &fx.billing, &advance_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let advance_total = body["total_gross"].as_str().unwrap().to_string();
    pay(&fx.app, &fx.billing, &advance_id, &advance_total).await;

    let final_invoice = create_draft(&fx.app, &fx.billing, &quote, "final").await;
    let final_id = final_invoice["id"].as_str().unwrap().to_string();
    let (status, body) = set_invoice_payer(
        &fx.app,
        &fx.billing,
        &final_id,
        json!({
            "payer_contact_name": patient_name,
            "payer_role": "invoice_address",
            "payer_address_street": "Nebenweg 7",
            "payer_address_zip": "80331",
            "payer_address_city": "München",
            "payer_address_country": "DE",
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let asks_about_advances =
        body["release_checks"]["warnings"]
            .as_array()
            .is_some_and(|warnings| {
                warnings
                    .iter()
                    .any(|warning| warning["code"] == "advance_recipient_mismatch")
            });
    assert!(!asks_about_advances, "{body}");

    let (status, released) = release(&fx, &fx.billing, &final_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{released}");
    assert_eq!(
        released["prepayment_applied_amount"], advance_total,
        "{released}"
    );
    let snapshot: Value =
        sqlx::query_scalar("SELECT recipient_snapshot FROM invoices WHERE id = $1::uuid")
            .bind(&final_id)
            .fetch_one(&fx.pool)
            .await
            .unwrap();
    let noted = &snapshot["confirmations"]["advance_recipient_mismatch"];
    assert_eq!(
        noted["advance_invoice_numbers"],
        json!([advance_number(&fx.pool, &advance_id).await]),
        "{snapshot}"
    );
    assert_eq!(noted["same_person"], true, "{snapshot}");
    assert_eq!(noted["by"], Value::Null, "nobody was asked: {snapshot}");
}
