//! GoBD correction documents and dunning rules (status audit 2026-09-28,
//! Q2, Q3/Q4, Q9/Q10, Q14): cancellation documents of released invoices,
//! gapless archived credit notes, the "credited" display status, dunning
//! blocks, the grace period and debt states that stop automatic dunning.

use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

fn auth_header(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

async fn request_json(
    app: &axum::Router,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("Authorization", bearer)
                .header("Content-Type", "application/json")
                .body(body.map_or_else(Body::empty, |value| {
                    Body::from(serde_json::to_vec(&value).unwrap())
                }))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

/// Status, `x-gmed-invoice-document` header and PDF body of a download.
async fn download(app: &axum::Router, path: &str, bearer: &str) -> (StatusCode, String, Vec<u8>) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(path)
                .header("Authorization", bearer)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let source = response
        .headers()
        .get("x-gmed-invoice-document")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = axum::body::to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap()
        .to_vec();
    (status, source, bytes)
}

/// A released EUR invoice with a 19 % service and a 0 % pass-through hotel.
async fn seed_released_invoice(
    pool: &PgPool,
    admin_id: Uuid,
    tag: &str,
    due_in_days: i32,
) -> (Uuid, Uuid, Uuid) {
    seed_released_invoice_to(pool, admin_id, tag, due_in_days, false).await
}

/// The same invoice; `with_address` gives the patient a German postal
/// address before the release freezes the recipient (the e-invoice needs
/// the buyer's country).
async fn seed_released_invoice_to(
    pool: &PgPool,
    admin_id: Uuid,
    tag: &str,
    due_in_days: i32,
    with_address: bool,
) -> (Uuid, Uuid, Uuid) {
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (
                patient_id, first_name, last_name, birth_date, gender, created_by, languages
           ) VALUES ($1, 'Storno', 'Test', '1985-03-04', 'diverse', $2, ARRAY['de'])
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    if with_address {
        set_patient_address(pool, patient_id).await;
    }
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
                order_id, patient_id, invoice_number, invoice_type, status,
                issued_at, due_date, total_net, total_vat, total_gross,
                paid_amount, line_items, portal_visible,
                hide_amounts_from_patient, created_by
           ) VALUES (
                $1, $2, $3, 'final', 'sent', now() - interval '20 days',
                CURRENT_DATE + $5, 981.50, 95, 1076.50, 0,
                '[{"description":"Behandlungsorganisation","quantity":"1","unit_price":"500","vat_rate":"19","is_cost_passthrough":false,"line_net":"500","line_vat":"95","line_gross":"595"},
                  {"description":"Hotel","quantity":"3","unit_price":"160.5","vat_rate":"0","is_cost_passthrough":true,"line_net":"481.50","line_vat":"0","line_gross":"481.50"}]',
                true, false, $4
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-{tag}"))
    .bind(admin_id)
    .bind(due_in_days)
    .fetch_one(pool)
    .await
    .unwrap();
    (patient_id, order_id, invoice_id)
}

async fn audit_count(pool: &PgPool, action: &str, invoice_id: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = $1 AND entity_type = 'invoice' AND entity_id = $2",
    )
    .bind(action)
    .bind(invoice_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn counter(pool: &PgPool, series: &str) -> i64 {
    sqlx::query_scalar("SELECT last_value FROM invoice_document_number_counters WHERE series = $1")
        .bind(series)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn cancelling_a_released_invoice_issues_an_archived_cancellation_document() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = format!("storno-{}", Uuid::new_v4().simple());
    let (_, _, invoice_id) = seed_released_invoice(&ctx.pool, ctx.admin_id, &tag, 10).await;
    let (_, _, second_id) =
        seed_released_invoice(&ctx.pool, ctx.admin_id, &format!("{tag}-2"), 10).await;
    let ceo = auth_header(ctx.admin_id, "ceo");

    let (status, cancelled) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &ceo,
        Some(json!({ "status": "cancelled", "reason": "Behandlung abgesagt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled:?}");
    assert_eq!(cancelled["status"], "cancelled");
    let storno = &cancelled["storno_document"];
    let number = storno["document_number"].as_str().unwrap().to_string();
    assert!(number.starts_with("STORNO-"), "{storno:?}");
    assert_eq!(storno["original_invoice_number"], format!("INV-{tag}"));
    assert_eq!(storno["reason"], "Behandlung abgesagt");
    assert_eq!(storno["amount_gross"], "-1076.5");
    assert_eq!(storno["amount_vat"], "-95");
    let breakdown = storno["vat_breakdown"].as_array().unwrap();
    assert_eq!(breakdown.len(), 2, "{breakdown:?}");
    assert_eq!(breakdown[0]["gross"], "-481.5");
    assert_eq!(breakdown[1]["vat"], "-95");
    assert_eq!(storno["stored_document"]["generation_trigger"], "issue");
    // The audit row is written in the cancelling transaction.
    assert_eq!(
        audit_count(&ctx.pool, "update_invoice_status", invoice_id).await,
        1
    );

    let (status, source, bytes) = download(
        &ctx.app,
        &format!("/api/v1/invoices/{invoice_id}/storno/pdf"),
        &ceo,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(source, "stored");
    assert!(bytes.starts_with(b"%PDF"));

    // A second cancellation is refused: the document keeps its reason
    // (QA 2026-11-01, it answered 200 and ignored the new reason).
    let before = counter(&ctx.pool, "invoice_storno").await;
    let (status, repeated) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &ceo,
        Some(json!({ "status": "cancelled", "reason": "Anderer Grund" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{repeated:?}");
    assert_eq!(counter(&ctx.pool, "invoice_storno").await, before);

    // A released invoice is cancelled only with a reason of 3 to 1000
    // characters, like every other reversal (QA T4-14): without one nothing
    // changes and no number is taken.
    let before = counter(&ctx.pool, "invoice_storno").await;
    for body in [
        json!({ "status": "cancelled" }),
        json!({ "status": "cancelled", "reason": "  " }),
        json!({ "status": "cancelled", "reason": "ab" }),
        json!({ "status": "cancelled", "reason": "x".repeat(1001) }),
    ] {
        let (status, refused) = request_json(
            &ctx.app,
            "POST",
            &format!("/api/v1/invoices/{second_id}/status"),
            &ceo,
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused:?}");
        assert_eq!(refused["error"], "storno_reason_required");
    }
    assert_eq!(counter(&ctx.pool, "invoice_storno").await, before);
    assert_eq!(invoice_status(&ctx.pool, second_id).await, "sent");
    let stornos: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM invoice_storno_documents WHERE invoice_id = $1")
            .bind(second_id)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(stornos, 0);

    // The next cancellation takes the next number of the range.
    let (status, second) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{second_id}/status"),
        &ceo,
        Some(json!({ "status": "cancelled", "reason": "Doppelt ausgestellt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second:?}");
    assert_eq!(counter(&ctx.pool, "invoice_storno").await, before + 1);
    assert_eq!(second["storno_document"]["reason"], "Doppelt ausgestellt");

    // The document is final.
    let changed =
        sqlx::query("UPDATE invoice_storno_documents SET reason = 'x' WHERE invoice_id = $1")
            .bind(invoice_id)
            .execute(&ctx.pool)
            .await;
    assert!(changed.is_err());
}

#[tokio::test]
async fn cancelling_a_draft_issues_no_cancellation_document() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = format!("storno-draft-{}", Uuid::new_v4().simple());
    let (_, _, invoice_id) = seed_released_invoice(&ctx.pool, ctx.admin_id, &tag, 10).await;
    // A second invoice of the same order as an unnumbered draft.
    let draft_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (order_id, patient_id, invoice_type, status, total_net, total_vat,
                                 total_gross, line_items, created_by)
           SELECT order_id, patient_id, 'interim', 'draft', 10, 0, 10, '[]', created_by
           FROM invoices WHERE id = $1
           RETURNING id"#,
    )
    .bind(invoice_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let ceo = auth_header(ctx.admin_id, "ceo");
    let (status, cancelled) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{draft_id}/status"),
        &ceo,
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled:?}");
    assert!(cancelled["storno_document"].is_null());
}

/// QA T5-28: the list search finds an invoice by the number of its credit
/// note or of its cancellation document, not only by its own number.
#[tokio::test]
async fn the_invoice_list_search_finds_credit_note_and_storno_numbers() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = format!("search-cn-{}", Uuid::new_v4().simple());
    let (_, _, credited_id) = seed_released_invoice(&ctx.pool, ctx.admin_id, &tag, 10).await;
    let (_, _, cancelled_id) =
        seed_released_invoice(&ctx.pool, ctx.admin_id, &format!("{tag}-2"), 10).await;
    let ceo = auth_header(ctx.admin_id, "ceo");
    let today = gmed_server::app_time::today().to_string();

    let (status, credit) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{credited_id}/credit-notes"),
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{ "line_index": 0 }],
            "reason": "Teilweise nicht erbracht",
            "issued_on": today,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{credit:?}");
    let credit_id =
        Uuid::parse_str(credit["credit_note_transaction_id"].as_str().unwrap()).unwrap();
    let credit_number: String = sqlx::query_scalar(
        "SELECT document_number FROM invoice_credit_note_transactions WHERE id = $1",
    )
    .bind(credit_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    let (status, cancelled) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{cancelled_id}/status"),
        &ceo,
        Some(json!({ "status": "cancelled", "reason": "Doppelt ausgestellt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled:?}");
    let storno_number: String = sqlx::query_scalar(
        "SELECT document_number FROM invoice_storno_documents WHERE invoice_id = $1",
    )
    .bind(cancelled_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    for (search, expected, other) in [
        (credit_number.as_str(), credited_id, cancelled_id),
        (storno_number.as_str(), cancelled_id, credited_id),
    ] {
        let (status, list) = request_json(
            &ctx.app,
            "GET",
            &format!("/api/v1/invoices?search={search}"),
            &ceo,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{list:?}");
        let ids: Vec<&str> = list["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert!(
            ids.contains(&expected.to_string().as_str()),
            "{search}: {ids:?}"
        );
        assert!(
            !ids.contains(&other.to_string().as_str()),
            "{search}: {ids:?}"
        );
    }
}

/// QA 2026-10-31: cash that went back leaves nothing to reverse. The trigger
/// counted the payment only and answered the cancellation with a 500.
#[tokio::test]
async fn an_invoice_whose_cash_was_refunded_can_be_cancelled() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = format!("cancel-refunded-{}", Uuid::new_v4().simple());
    let (_, _, invoice_id) = seed_released_invoice(&ctx.pool, ctx.admin_id, &tag, 10).await;
    let ceo = auth_header(ctx.admin_id, "ceo");
    let today = gmed_server::app_time::today().to_string();
    let path = format!("/api/v1/invoices/{invoice_id}");

    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &format!("{path}/payments"),
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": "1076.50",
            "payment_method": "bank_transfer",
            "received_on": today,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    let (status, credit) = request_json(
        &ctx.app,
        "POST",
        &format!("{path}/credit-notes"),
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{ "line_index": 0 }, { "line_index": 1 }],
            "reason": "Behandlung abgesagt",
            "issued_on": today,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{credit:?}");
    let credit_id = credit["credit_note_transaction_id"].as_str().unwrap();
    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &format!("{path}/refunds"),
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": "1076.50",
            "payment_method": "bank_transfer",
            "refunded_on": today,
            "reason": "Rückzahlung an den Patienten",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &format!("{path}/credit-notes/{credit_id}/reversal"),
        &ceo,
        Some(json!({ "reason": "Stattdessen Storno" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");

    let (status, cancelled) = request_json(
        &ctx.app,
        "POST",
        &format!("{path}/status"),
        &ceo,
        Some(json!({ "status": "cancelled", "reason": "Behandlung abgesagt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled:?}");
    assert_eq!(cancelled["status"], "cancelled");

    // Money still held keeps refusing, in the application and the trigger.
    let held_tag = format!("{tag}-held");
    let (_, _, held) = seed_released_invoice(&ctx.pool, ctx.admin_id, &held_tag, 10).await;
    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{held}/payments"),
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": "100",
            "payment_method": "bank_transfer",
            "received_on": today,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    let error = sqlx::query("UPDATE invoices SET status = 'cancelled' WHERE id = $1")
        .bind(held)
        .execute(&ctx.pool)
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("must be reversed or released"),
        "{error}"
    );
}

#[tokio::test]
async fn credit_notes_are_numbered_without_gaps_archived_and_fully_credited_shows_credited() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = format!("cn-gapless-{}", Uuid::new_v4().simple());
    let (patient_id, _, invoice_id) =
        seed_released_invoice(&ctx.pool, ctx.admin_id, &tag, 10).await;
    let ceo = auth_header(ctx.admin_id, "ceo");
    let today = gmed_server::app_time::today().to_string();

    // A refused credit note (more than the line) takes no number.
    let before = counter(&ctx.pool, "credit_note").await;
    let (status, _) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/credit-notes"),
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{ "line_index": 1, "amount_gross": "999" }],
            "reason": "Zu viel",
            "issued_on": today,
        })),
    )
    .await;
    assert!(status.is_client_error());
    assert_eq!(counter(&ctx.pool, "credit_note").await, before);

    // Crediting every line: one number, a stored document, credited status.
    let (status, created) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/credit-notes"),
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{ "line_index": 0 }, { "line_index": 1 }],
            "reason": "Leistung entfallen",
            "issued_on": today,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let sequence = counter(&ctx.pool, "credit_note").await;
    assert_eq!(sequence, before + 1);
    assert!(
        created["document_number"]
            .as_str()
            .unwrap()
            .ends_with(&format!("{sequence:06}"))
    );
    assert_eq!(
        audit_count(&ctx.pool, "credit_note_created", invoice_id).await,
        1
    );
    let credit_id = created["credit_note_transaction_id"]
        .as_str()
        .unwrap()
        .to_string();
    let stored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM invoice_documents WHERE credit_note_transaction_id = $1::uuid AND generation_trigger = 'issue'",
    )
    .bind(&credit_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(stored, 1);
    let (status, source, first) = download(
        &ctx.app,
        &format!("/api/v1/invoices/{invoice_id}/credit-notes/{credit_id}/pdf"),
        &ceo,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(source, "stored");
    // A changed agency profile does not change the archived document.
    sqlx::query(
        "UPDATE system_settings SET value = '\"GMED Test Renamed\"' WHERE key = 'agency_name'",
    )
    .execute(&ctx.pool)
    .await
    .ok();
    let (_, _, second) = download(
        &ctx.app,
        &format!("/api/v1/invoices/{invoice_id}/credit-notes/{credit_id}/pdf"),
        &ceo,
    )
    .await;
    assert_eq!(first, second);

    assert_eq!(created["invoice"]["status"], "paid");
    assert_eq!(created["invoice"]["display_status"], "credited");
    let (status, list) = request_json(
        &ctx.app,
        "GET",
        &format!("/api/v1/invoices?patient_id={patient_id}&status=credited"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list:?}");
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["display_status"], "credited");
    let (_, paid) = request_json(
        &ctx.app,
        "GET",
        &format!("/api/v1/invoices?patient_id={patient_id}&status=paid"),
        &ceo,
        None,
    )
    .await;
    assert!(paid["items"].as_array().unwrap().is_empty(), "{paid:?}");

    // The reversal is numbered from the same range and archived as well.
    let (status, reversed) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/credit-notes/{credit_id}/reversal"),
        &ceo,
        Some(json!({ "reason": "Irrtum" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reversed:?}");
    assert_eq!(counter(&ctx.pool, "credit_note").await, sequence + 1);
    assert_ne!(reversed["invoice"]["display_status"], "credited");
    let reversal_id = reversed["reversal_transaction_id"].as_str().unwrap();
    let stored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM invoice_documents WHERE credit_note_transaction_id = $1::uuid",
    )
    .bind(reversal_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(stored, 1);
}

/// Client 2026-11-21: every invoice document is German. The correction
/// documents followed the patient's language until 2026-11-29 (PROD data
/// check I04 found an English Stornorechnung).
#[tokio::test]
async fn corrections_of_a_non_german_patient_are_stored_in_german() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = format!("corr-de-{}", Uuid::new_v4().simple());
    let (credit_patient, _, credit_invoice) =
        seed_released_invoice(&ctx.pool, ctx.admin_id, &tag, 10).await;
    let (storno_patient, _, storno_invoice) =
        seed_released_invoice(&ctx.pool, ctx.admin_id, &format!("{tag}-2"), 10).await;
    sqlx::query("UPDATE patients SET languages = ARRAY['en', 'uk'] WHERE id = ANY($1)")
        .bind(vec![credit_patient, storno_patient])
        .execute(&ctx.pool)
        .await
        .unwrap();
    let ceo = auth_header(ctx.admin_id, "ceo");

    let (status, created) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{credit_invoice}/credit-notes"),
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{ "line_index": 0 }],
            "reason": "Leistung entfallen",
            "issued_on": gmed_server::app_time::today().to_string(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let (status, cancelled) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{storno_invoice}/status"),
        &ceo,
        Some(json!({ "status": "cancelled", "reason": "Behandlung abgesagt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled:?}");

    let languages: Vec<String> = sqlx::query_scalar(
        "SELECT document_language FROM invoice_documents WHERE invoice_id = ANY($1) AND (credit_note_transaction_id IS NOT NULL OR storno_document_id IS NOT NULL)",
    )
    .bind(vec![credit_invoice, storno_invoice])
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(languages, vec!["de".to_string(), "de".to_string()]);
}

async fn seed_agency_einvoice_settings(pool: &PgPool, admin_id: Uuid) {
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

async fn set_patient_address(pool: &PgPool, patient_id: Uuid) {
    sqlx::query(
        r#"UPDATE patients
           SET address_street = 'Patientenweg 9', address_zip = '80331',
               address_city = 'München', address_country = 'Deutschland'
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(pool)
    .await
    .unwrap();
}

fn embeds_xml(pdf: &[u8]) -> bool {
    pdf.windows(12).any(|window| window == b"factur-x.xml")
}

/// Owner decision 2026-11-17: credit notes, their reversals and
/// Stornorechnungen carry an EN 16931 e-invoice embedded in their archived
/// PDF, downloadable as XML by staff who read invoices. A document stored
/// without XML keeps its PDF.
#[tokio::test]
async fn corrections_carry_an_einvoice_in_their_archived_pdf() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    seed_agency_einvoice_settings(&ctx.pool, ctx.admin_id).await;
    let tag = format!("cn-xml-{}", Uuid::new_v4().simple());
    let (_, _, invoice_id) =
        seed_released_invoice_to(&ctx.pool, ctx.admin_id, &tag, 10, true).await;
    let ceo = auth_header(ctx.admin_id, "ceo");
    let today = gmed_server::app_time::today().to_string();

    // Rechnungskorrektur of the 19 % line: 381, positive amounts.
    let (status, created) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/credit-notes"),
        &ceo,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "lines": [{ "line_index": 0 }],
            "reason": "Leistung entfallen",
            "issued_on": today,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let credit_id = created["credit_note_transaction_id"]
        .as_str()
        .unwrap()
        .to_string();
    let credit_number = created["document_number"].as_str().unwrap().to_string();
    let xml_path = format!("/api/v1/invoices/{invoice_id}/credit-notes/{credit_id}/zugferd.xml");
    let (status, source, xml) = download(&ctx.app, &xml_path, &ceo).await;
    let xml = String::from_utf8(xml).unwrap();
    assert_eq!(status, StatusCode::OK, "{xml}");
    assert_eq!(source, "stored");
    assert!(xml.contains("<ram:TypeCode>381</ram:TypeCode>"), "{xml}");
    assert!(xml.contains(&format!("<ram:ID>{credit_number}</ram:ID>")));
    assert!(
        xml.contains("<ram:GrandTotalAmount>595.00</ram:GrandTotalAmount>"),
        "{xml}"
    );
    assert!(xml.contains(&format!(
        "<ram:InvoiceReferencedDocument><ram:IssuerAssignedID>INV-{tag}</ram:IssuerAssignedID>"
    )));
    assert!(xml.contains("<ram:CategoryCode>S</ram:CategoryCode>"));
    support::export_einvoice_sample("credit-note.xml", xml.as_bytes());
    let (status, _, pdf) = download(
        &ctx.app,
        &format!("/api/v1/invoices/{invoice_id}/credit-notes/{credit_id}/pdf"),
        &ceo,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        embeds_xml(&pdf),
        "the archived credit note is a ZUGFeRD hybrid"
    );
    support::export_einvoice_sample("hybrid-credit-note.pdf", &pdf);
    assert_eq!(
        audit_count(&ctx.pool, "download_credit_note_zugferd_xml", invoice_id).await,
        1
    );

    // Its reversal owes the amount again: 380 referring to the credit note.
    let (status, reversed) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/credit-notes/{credit_id}/reversal"),
        &ceo,
        Some(json!({ "reason": "Irrtum" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reversed:?}");
    let reversal_id = reversed["reversal_transaction_id"].as_str().unwrap();
    let (status, source, reversal_xml) = download(
        &ctx.app,
        &format!("/api/v1/invoices/{invoice_id}/credit-notes/{reversal_id}/zugferd.xml"),
        &ceo,
    )
    .await;
    let reversal_xml = String::from_utf8(reversal_xml).unwrap();
    assert_eq!(status, StatusCode::OK, "{reversal_xml}");
    assert_eq!(source, "stored");
    assert!(reversal_xml.contains("<ram:TypeCode>380</ram:TypeCode>"));
    assert!(reversal_xml.contains(&format!(
        "<ram:IssuerAssignedID>{credit_number}</ram:IssuerAssignedID>"
    )));
    support::export_einvoice_sample("credit-note-reversal.xml", reversal_xml.as_bytes());

    // Stornorechnung: 381 over the whole invoice.
    let storno_tag = format!("{tag}-storno");
    let (_, _, storno_invoice) =
        seed_released_invoice_to(&ctx.pool, ctx.admin_id, &storno_tag, 10, true).await;
    let (status, cancelled) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{storno_invoice}/status"),
        &ceo,
        Some(json!({ "status": "cancelled", "reason": "Behandlung abgesagt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled:?}");
    let storno_xml_path = format!("/api/v1/invoices/{storno_invoice}/storno/zugferd.xml");
    let (status, source, storno_xml) = download(&ctx.app, &storno_xml_path, &ceo).await;
    let storno_xml = String::from_utf8(storno_xml).unwrap();
    assert_eq!(status, StatusCode::OK, "{storno_xml}");
    assert_eq!(source, "stored");
    assert!(storno_xml.contains("<ram:TypeCode>381</ram:TypeCode>"));
    assert!(storno_xml.contains("<ram:GrandTotalAmount>1076.50</ram:GrandTotalAmount>"));
    assert!(storno_xml.contains("<ram:CategoryCode>E</ram:CategoryCode>"));
    // Negated stored rows: no signed zero (BR-E-09 read it as VAT ≠ 0).
    assert!(!storno_xml.contains(">-0"), "{storno_xml}");
    assert!(storno_xml.contains(&format!(
        "<ram:IssuerAssignedID>INV-{storno_tag}</ram:IssuerAssignedID>"
    )));
    support::export_einvoice_sample("storno.xml", storno_xml.as_bytes());
    let (_, _, storno_pdf) = download(
        &ctx.app,
        &format!("/api/v1/invoices/{storno_invoice}/storno/pdf"),
        &ceo,
    )
    .await;
    assert!(embeds_xml(&storno_pdf));
    support::export_einvoice_sample("hybrid-storno.pdf", &storno_pdf);

    // Staff who read invoices may download it; others not.
    let billing = seed_user_with_role(&ctx.pool, &tag, "billing").await;
    let (status, _, _) = download(&ctx.app, &xml_path, &auth_header(billing, "billing")).await;
    assert_eq!(status, StatusCode::OK);
    let interpreter = seed_user_with_role(&ctx.pool, &tag, "interpreter").await;
    for path in [&xml_path, &storno_xml_path] {
        let (status, _, _) =
            download(&ctx.app, path, &auth_header(interpreter, "interpreter")).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
    // A patient manager without the patient: no access.
    let manager = seed_user_with_role(&ctx.pool, &tag, "patient_manager").await;
    let (status, _, _) = download(
        &ctx.app,
        &xml_path,
        &auth_header(manager, "patient_manager"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // There is no portal route for the XML.
    let (status, _, _) = download(
        &ctx.app,
        &format!("/api/v1/me/invoices/{storno_invoice}/storno/zugferd.xml"),
        &ceo,
    )
    .await;
    assert!(status.is_client_error(), "{status}");

    // A Storno that cannot carry XML (the released invoice's frozen
    // recipient has no country) is stored as a plain PDF; the XML route says
    // what is missing instead of inventing a buyer.
    let old_tag = format!("{tag}-old");
    let (old_patient, _, old_invoice) =
        seed_released_invoice(&ctx.pool, ctx.admin_id, &old_tag, 10).await;
    let (status, _) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{old_invoice}/status"),
        &ceo,
        Some(json!({ "status": "cancelled", "reason": "Behandlung abgesagt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let old_xml_path = format!("/api/v1/invoices/{old_invoice}/storno/zugferd.xml");
    let (status, _, body) = download(&ctx.app, &old_xml_path, &ceo).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(String::from_utf8_lossy(&body).contains("buyer_country"));
    // The archived recipient decides, not today's patient address.
    set_patient_address(&ctx.pool, old_patient).await;
    let (status, _, _) = download(&ctx.app, &old_xml_path, &ceo).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, _, old_pdf) = download(
        &ctx.app,
        &format!("/api/v1/invoices/{old_invoice}/storno/pdf"),
        &ceo,
    )
    .await;
    assert!(!embeds_xml(&old_pdf), "the archived PDF is not rewritten");
}

async fn seed_user_with_role(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $2)
           RETURNING id"#,
    )
    .bind(format!("{tag}-{role}@example.com"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn run_scheduler(ctx: &support::TestSuiteContext) {
    gmed_server::routes::invoices::run_auto_dunning_scheduler_once(&ctx.state)
        .await
        .unwrap();
}

async fn dunning_levels(pool: &PgPool, invoice_id: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT level FROM invoice_dunning_events WHERE invoice_id = $1 ORDER BY sent_at, created_at",
    )
    .bind(invoice_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn invoice_status(pool: &PgPool, invoice_id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// QA 2026-10-31: a reminder demands what the statement and the portal show
/// as to pay, not money GMED already holds.
#[tokio::test]
async fn reminders_leave_out_money_gmed_already_holds() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = format!("net-dunning-{}", Uuid::new_v4().simple());
    let ceo = auth_header(ctx.admin_id, "ceo");
    let seed_paid_advance = |final_invoice: Uuid, number: String, amount: i64| {
        let pool = ctx.pool.clone();
        async move {
            sqlx::query(
                r#"INSERT INTO invoices (
                        order_id, patient_id, invoice_number, invoice_type, status, issued_at,
                        total_net, total_vat, total_gross, paid_amount, line_items, created_by
                   )
                   SELECT order_id, patient_id, $2, 'advance', 'paid', now() - interval '40 days',
                          $3, 0, $3, $3, '[]', created_by
                   FROM invoices WHERE id = $1"#,
            )
            .bind(final_invoice)
            .bind(number)
            .bind(amount)
            .execute(&pool)
            .await
            .unwrap();
        }
    };

    // 1076,50 € open, 1000 € of it held as a paid advance not credited yet.
    let (_, _, partly) = seed_released_invoice(&ctx.pool, ctx.admin_id, &tag, -30).await;
    seed_paid_advance(partly, format!("ADV-{tag}"), 1000).await;
    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{partly}/dunning"),
        &ceo,
        Some(json!({ "level": "first" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let demanded: rust_decimal::Decimal = sqlx::query_scalar(
        "SELECT balance_due FROM invoice_dunning_events WHERE invoice_id = $1 AND level = 'first'",
    )
    .bind(partly)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(demanded, rust_decimal::Decimal::new(7650, 2));

    // Everything is covered: no reminder, by hand or by the scheduler.
    let covered_tag = format!("{tag}-covered");
    let (_, _, covered) = seed_released_invoice(&ctx.pool, ctx.admin_id, &covered_tag, -30).await;
    seed_paid_advance(covered, format!("ADV-{covered_tag}"), 1077).await;
    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{covered}/dunning"),
        &ceo,
        Some(json!({ "level": "first" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
    run_scheduler(&ctx).await;
    assert!(dunning_levels(&ctx.pool, covered).await.is_empty());
    assert_eq!(invoice_status(&ctx.pool, covered).await, "sent");

    // An open advance invoice is reminded as before (decision Q4).
    let advance_tag = format!("{tag}-advance");
    let (_, _, sibling) = seed_released_invoice(&ctx.pool, ctx.admin_id, &advance_tag, 10).await;
    let advance: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
                order_id, patient_id, invoice_number, invoice_type, status, issued_at, due_date,
                total_net, total_vat, total_gross, paid_amount, line_items, created_by
           )
           SELECT order_id, patient_id, $2, 'advance', 'sent', now() - interval '40 days',
                  CURRENT_DATE - 30, 100, 0, 100, 0, '[]', created_by
           FROM invoices WHERE id = $1
           RETURNING id"#,
    )
    .bind(sibling)
    .bind(format!("ADV-{advance_tag}"))
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{advance}/dunning"),
        &ceo,
        Some(json!({ "level": "first" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
}

#[tokio::test]
async fn dunning_respects_blocks_grace_period_and_debt_states() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = format!("dunning-rules-{}", Uuid::new_v4().simple());
    let ceo = auth_header(ctx.admin_id, "ceo");
    // Due 3 days ago: overdue, but still inside the 7-day grace period.
    let (_, _, in_grace) =
        seed_released_invoice(&ctx.pool, ctx.admin_id, &format!("{tag}-grace"), -3).await;
    // Due 20 days ago: first reminder is due.
    let (_, _, late) =
        seed_released_invoice(&ctx.pool, ctx.admin_id, &format!("{tag}-late"), -20).await;
    // Due 20 days ago, but a payment plan runs for the order.
    let (_, plan_order, on_plan) =
        seed_released_invoice(&ctx.pool, ctx.admin_id, &format!("{tag}-plan"), -20).await;
    sqlx::query("INSERT INTO order_debt_management (order_id, status) VALUES ($1, 'payment_plan')")
        .bind(plan_order)
        .execute(&ctx.pool)
        .await
        .unwrap();
    // Due 20 days ago, blocked for dunning.
    let (_, _, blocked) =
        seed_released_invoice(&ctx.pool, ctx.admin_id, &format!("{tag}-blocked"), -20).await;
    let (status, detail) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{blocked}/dunning-block"),
        &ceo,
        Some(json!({ "reason": "Reklamation offen" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail:?}");
    assert_eq!(
        detail["dunning_block"]["active"]["reason"],
        "Reklamation offen"
    );
    assert_eq!(
        audit_count(&ctx.pool, "set_invoice_dunning_block", blocked).await,
        1
    );

    run_scheduler(&ctx).await;

    assert_eq!(invoice_status(&ctx.pool, in_grace).await, "overdue");
    assert!(dunning_levels(&ctx.pool, in_grace).await.is_empty());
    assert_eq!(
        dunning_levels(&ctx.pool, late).await,
        vec!["first".to_string()]
    );
    assert_eq!(
        audit_count(&ctx.pool, "auto_create_invoice_dunning_event", late).await,
        1
    );
    assert_eq!(invoice_status(&ctx.pool, on_plan).await, "overdue");
    assert!(dunning_levels(&ctx.pool, on_plan).await.is_empty());
    assert_eq!(invoice_status(&ctx.pool, blocked).await, "sent");
    assert!(dunning_levels(&ctx.pool, blocked).await.is_empty());

    // Manual dunning is refused while the block is active.
    let (status, _) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{blocked}/dunning"),
        &ceo,
        Some(json!({ "level": "first" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Overdue back to sent needs a reason and sets a block the scheduler keeps.
    let (status, _) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{in_grace}/status"),
        &ceo,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, back) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{in_grace}/status"),
        &ceo,
        Some(json!({ "status": "sent", "reason": "Zahlung zugesagt bis Monatsende" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{back:?}");
    assert_eq!(back["status"], "sent");
    assert_eq!(
        back["dunning_block"]["active"]["reason"],
        "Zahlung zugesagt bis Monatsende"
    );
    run_scheduler(&ctx).await;
    assert_eq!(invoice_status(&ctx.pool, in_grace).await, "sent");

    // Clearing the block (with a reason) lets the scheduler escalate again.
    let (status, cleared) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{blocked}/dunning-block/clear"),
        &ceo,
        Some(json!({ "reason": "Reklamation erledigt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cleared:?}");
    assert!(cleared["dunning_block"]["active"].is_null());
    assert_eq!(
        cleared["dunning_block"]["history"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    run_scheduler(&ctx).await;
    assert_eq!(invoice_status(&ctx.pool, blocked).await, "overdue");
    assert_eq!(
        dunning_levels(&ctx.pool, blocked).await,
        vec!["first".to_string()]
    );

    // Billing's read-only colleagues cannot block.
    let assistant_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', 'Assistant', 'ceo_assistant')
           RETURNING id"#,
    )
    .bind(format!("{tag}-assistant@example.com"))
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let assistant = auth_header(assistant_id, "ceo_assistant");
    let (status, _) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{late}/dunning-block"),
        &assistant,
        Some(json!({ "reason": "Nicht erlaubt" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

const PRINTED_REMARK: &str = "Bitte überweisen Sie bis zum Fälligkeitsdatum.";

/// A released invoice with a printed remark, of the order of `sibling_id`.
async fn seed_released_invoice_with_remark(pool: &PgPool, sibling_id: Uuid, number: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO invoices (
                order_id, patient_id, invoice_number, invoice_type, status, issued_at,
                due_date, total_net, total_vat, total_gross, paid_amount, line_items,
                portal_visible, notes, created_by
           )
           SELECT order_id, patient_id, $2, 'interim', 'sent', issued_at, due_date, total_net,
                  total_vat, total_gross, 0, line_items, true, $3, created_by
           FROM invoices WHERE id = $1
           RETURNING id"#,
    )
    .bind(sibling_id)
    .bind(number)
    .bind(PRINTED_REMARK)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn invoice_notes(pool: &PgPool, invoice_id: Uuid) -> Option<String> {
    sqlx::query_scalar("SELECT notes FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// QA 2026-10-31: the printed remark, the positions and the totals are the
/// issued document. The status route refuses a new remark, and the database
/// refuses all three, whatever the path.
#[tokio::test]
async fn a_released_invoice_keeps_its_remark_positions_and_totals() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = format!("frozen-{}", Uuid::new_v4().simple());
    let (_, _, sibling) = seed_released_invoice(&ctx.pool, ctx.admin_id, &tag, 10).await;
    let invoice_id =
        seed_released_invoice_with_remark(&ctx.pool, sibling, &format!("INV-{tag}-R")).await;
    let ceo = auth_header(ctx.admin_id, "ceo");
    let status_path = format!("/api/v1/invoices/{invoice_id}/status");

    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &status_path,
        &ceo,
        Some(json!({ "status": "sent", "notes": "Neuer Text nach der Ausstellung" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body:?}");
    assert_eq!(
        invoice_notes(&ctx.pool, invoice_id).await.as_deref(),
        Some(PRINTED_REMARK)
    );

    // The form's prefill, also with stray spaces, is no change; none neither.
    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &status_path,
        &ceo,
        Some(json!({ "status": "sent", "notes": format!("  {PRINTED_REMARK} ") })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &status_path,
        &ceo,
        Some(json!({ "status": "sent", "notes": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(
        invoice_notes(&ctx.pool, invoice_id).await.as_deref(),
        Some(PRINTED_REMARK)
    );

    for (statement, expected) in [
        (
            "UPDATE invoices SET notes = 'x' WHERE id = $1",
            "printed remark",
        ),
        (
            "UPDATE invoices SET line_items = '[]'::jsonb WHERE id = $1",
            "keeps its positions",
        ),
        (
            "UPDATE invoices SET total_gross = total_gross + 1 WHERE id = $1",
            "keeps its totals",
        ),
    ] {
        let error = sqlx::query(statement)
            .bind(invoice_id)
            .execute(&ctx.pool)
            .await
            .unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }

    // A draft is not issued: its remark stays editable.
    let draft_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (order_id, patient_id, invoice_type, status, total_net, total_vat,
                                 total_gross, line_items, created_by)
           SELECT order_id, patient_id, 'interim', 'draft', 10, 0, 10, '[]', created_by
           FROM invoices WHERE id = $1
           RETURNING id"#,
    )
    .bind(invoice_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &format!("/api/v1/invoices/{draft_id}/status"),
        &ceo,
        Some(json!({ "status": "draft", "notes": "Entwurfstext" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(
        invoice_notes(&ctx.pool, draft_id).await.as_deref(),
        Some("Entwurfstext")
    );
}

/// QA 2026-10-31: the invoice's remark is no reason: it was printed as
/// «Grund» on the cancellation document and taken as the dunning block reason.
#[tokio::test]
async fn the_printed_remark_is_no_storno_or_dunning_block_reason() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let tag = format!("remark-reason-{}", Uuid::new_v4().simple());
    let (_, _, sibling) = seed_released_invoice(&ctx.pool, ctx.admin_id, &tag, -5).await;
    let number = format!("INV-{tag}-R");
    let invoice_id = seed_released_invoice_with_remark(&ctx.pool, sibling, &number).await;
    let ceo = auth_header(ctx.admin_id, "ceo");
    let status_path = format!("/api/v1/invoices/{invoice_id}/status");

    sqlx::query("UPDATE invoices SET status = 'overdue' WHERE id = $1")
        .bind(invoice_id)
        .execute(&ctx.pool)
        .await
        .unwrap();
    let (status, body) = request_json(
        &ctx.app,
        "POST",
        &status_path,
        &ceo,
        Some(json!({ "status": "sent", "notes": PRINTED_REMARK })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");

    // The remark does not stand in for a missing reason: a Storno needs its
    // own reason (QA T4-14) ...
    let (status, refused) = request_json(
        &ctx.app,
        "POST",
        &status_path,
        &ceo,
        Some(json!({ "status": "cancelled", "notes": PRINTED_REMARK, "reason": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused:?}");
    assert_eq!(refused["error"], "storno_reason_required");

    // ... and with one, the remark never reaches the cancellation document.
    let (status, cancelled) = request_json(
        &ctx.app,
        "POST",
        &status_path,
        &ceo,
        Some(json!({ "status": "cancelled", "notes": PRINTED_REMARK, "reason": "Doppelt ausgestellt" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled:?}");
    let reason = cancelled["storno_document"]["reason"].as_str().unwrap();
    assert_eq!(reason, "Doppelt ausgestellt", "{number}");
    assert!(!reason.contains("überweisen"), "{reason}");
}
