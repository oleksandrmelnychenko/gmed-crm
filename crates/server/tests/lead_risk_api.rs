//! The points-based risk assessment of leads ("Trigger-Ablauf", owner spec
//! 2026-10-07): staff API, decisions with four eyes at level 3, the gate,
//! the ratchet and what the lead cabinet sees (neutral follow-up blocks
//! only). Synthetic data only.

use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";
const CONSENT_VERSION: &str = "2026-10-03";
const PDF: &[u8] = b"%PDF-1.4\n% synthetic identity document\n%%EOF\n";

struct TestApp {
    suite: support::TestSuiteContext,
    ceo_id: Uuid,
    pm_id: Uuid,
    sales_id: Uuid,
}

impl TestApp {
    fn bearer(&self, user_id: Uuid, role: &str) -> String {
        let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
        format!("Bearer {token}")
    }
    fn ceo(&self) -> String {
        self.bearer(self.ceo_id, "ceo")
    }
    fn pm(&self) -> String {
        self.bearer(self.pm_id, "patient_manager")
    }
    fn sales(&self) -> String {
        self.bearer(self.sales_id, "sales")
    }
    fn pool(&self) -> &PgPool {
        &self.suite.pool
    }
}

async fn seed_user(pool: &PgPool, role: &str, name: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!(
        "risk-{role}-{}@example.com",
        Uuid::new_v4().simple()
    ))
    .bind(name)
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn test_app() -> Option<TestApp> {
    let suite = support::suite_context(TEST_SECRET).await?;
    let ceo_id = seed_user(&suite.pool, "ceo", "Clara Chefin").await;
    let pm_id = seed_user(&suite.pool, "patient_manager", "Paula Manager").await;
    let sales_id = seed_user(&suite.pool, "sales", "Sam Sales").await;
    Some(TestApp {
        suite,
        ceo_id,
        pm_id,
        sales_id,
    })
}

async fn request(
    app: &TestApp,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let body = match body {
        Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
        None => Body::empty(),
    };
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/v1{path}"))
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(body)
        .unwrap();
    let response = app.suite.app.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn upload(app: &TestApp, path: &str, bearer: &str) -> (StatusCode, Value) {
    let boundary = format!("----gmed-risk-{}", Uuid::new_v4().simple());
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"pass.pdf\"\r\nContent-Type: application/pdf\r\n\r\n",
    );
    body.extend_from_slice(PDF);
    // Every upload is another scan: identical content is refused as a
    // duplicate since 2026-10-24.
    body.extend_from_slice(format!("\n%{}\n", Uuid::new_v4().simple()).as_bytes());
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1{path}"))
        .header("Authorization", bearer)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = app.suite.app.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// A lead staff work without a cabinet submit, with its citizenships.
async fn insert_lead(app: &TestApp, first_name: &str, citizenships: &[&str]) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, date_of_birth, citizenships, country,
                              email, created_by)
           VALUES ($1, 'Muster', '1980-04-02', $2, 'DE', $3, $4)
           RETURNING id"#,
    )
    .bind(first_name)
    .bind(
        citizenships
            .iter()
            .map(|code| code.to_string())
            .collect::<Vec<_>>(),
    )
    .bind(format!("lead-{}@example.com", Uuid::new_v4().simple()))
    .bind(app.pm_id)
    .fetch_one(app.pool())
    .await
    .unwrap()
}

async fn assessment(app: &TestApp, lead_id: Uuid) -> Value {
    let (status, body) = request(
        app,
        "GET",
        &format!("/leads/{lead_id}/risk-assessment"),
        &app.pm(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn stored_rows(app: &TestApp, lead_id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM lead_risk_assessments WHERE lead_id = $1")
        .bind(lead_id)
        .fetch_one(app.pool())
        .await
        .unwrap()
}

fn trigger<'a>(body: &'a Value, key: &str, subject: &str) -> Option<&'a Value> {
    body["triggers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|trigger| trigger["key"] == key && trigger["subject"] == subject)
}

async fn qualify(app: &TestApp, lead_id: Uuid) -> (StatusCode, Value) {
    request(
        app,
        "POST",
        &format!("/leads/{lead_id}/qualify"),
        &app.pm(),
        Some(json!({ "status": "qualified" })),
    )
    .await
}

fn held(response: &(StatusCode, Value)) -> bool {
    response.0 == StatusCode::CONFLICT && response.1["error"] == "risk_review_required"
}

async fn decide(app: &TestApp, bearer: &str, lead_id: Uuid, body: Value) -> (StatusCode, Value) {
    request(
        app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/decisions"),
        bearer,
        Some(body),
    )
    .await
}

#[tokio::test]
async fn staff_see_the_preview_then_the_assessment_decide_and_the_gate_follows() {
    let Some(app) = test_app().await else { return };
    // An Iranian citizen (list 2) without an identity document on file.
    let lead_id = insert_lead(&app, "Anna", &["IR"]).await;

    // Before the start nothing is stored: a live preview only.
    let before = assessment(&app, lead_id).await;
    assert!(before["started_at"].is_null(), "{before}");
    assert!(before["status"].is_null());
    assert_eq!(before["preview"]["level"], 2, "{before}");
    assert_eq!(before["preview"]["points"], 6);
    assert_eq!(stored_rows(&app, lead_id).await, 0);
    // The concierge (service side of a lead only) may not read it.
    let concierge = seed_user(app.pool(), "concierge", "Conny Concierge").await;
    let (status, _) = request(
        &app,
        "GET",
        &format!("/leads/{lead_id}/risk-assessment"),
        &app.bearer(concierge, "concierge"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The first gated call starts it and holds: level 2, nobody released.
    assert!(held(&qualify(&app, lead_id).await));
    let started = assessment(&app, lead_id).await;
    assert!(started["started_at"].is_string(), "{started}");
    assert_eq!(started["level"], 2);
    assert_eq!(started["patient_points"], 6);
    assert_eq!(started["points"], 6);
    let t1 = trigger(&started, "T1", "patient").expect("T1");
    assert_eq!(t1["variant"], "list_2");
    assert_eq!(t1["points"], 4);
    assert!(trigger(&started, "T12", "patient").is_some());
    // Level 2: the blocks of the triggers are open (F for the country, I
    // for the identity document).
    assert_eq!(started["blocks"]["F"]["open"], true, "{started}");
    assert_eq!(started["blocks"]["I"]["open"], true);
    // The source of funds (A) too: the § 15 GwG check needs it (QA 2026-10-10).
    assert_eq!(started["blocks"]["A"]["open"], true);
    assert_eq!(started["status"], "awaiting_answers");
    assert_eq!(started["four_eyes_required"], false);
    assert!(started["preview"].is_null());

    // Only reviewers decide, always with a reason.
    let (status, _) = decide(
        &app,
        &app.pm(),
        lead_id,
        json!({ "decision": "release", "reason": "Identity verified in person" }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "release", "reason": "ok" }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "reason_required");
    let (status, body) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "request_more", "reason": "Please describe the stay", "blocks": ["Z"] }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // Level 2: one reviewer releases at once; the gate lets the lead pass.
    let (status, released) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "release", "reason": "Residence and identity checked in the video call" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{released}");
    assert_eq!(released["status"], "released");
    assert!(!held(&qualify(&app, lead_id).await));

    // The ratchet: correcting the citizenship lowers nothing.
    sqlx::query("UPDATE leads SET citizenships = '{DE}' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let corrected = assessment(&app, lead_id).await;
    assert_eq!(corrected["level"], 2);
    assert_eq!(corrected["points"], 6);
    assert_eq!(
        trigger(&corrected, "T1", "patient").unwrap()["active"],
        false
    );
    assert_eq!(corrected["status"], "released");

    // A new trigger voids the release: a third party pays in cash.
    sqlx::query(
        r#"INSERT INTO lead_payer_declarations
               (lead_id, payer_kind, payer_type, first_name, last_name, relationship_kind,
                payment_method)
           VALUES ($1, 'third_party', 'person', 'Viktor', 'Zahler', 'friend', 'cash')"#,
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    let raised = assessment(&app, lead_id).await;
    assert_ne!(raised["status"], "released", "{raised}");
    // T4 1 + T5 2 + T9 3 = 6 for the payer (cash 3 since 2026-11-21); the
    // higher subject counts.
    assert_eq!(raised["payer_points"], 6, "{raised}");
    assert_eq!(raised["points"], 6);
    assert!(held(&qualify(&app, lead_id).await));
    // History and decisions are kept.
    let kinds: Vec<&str> = raised["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert!(
        kinds.contains(&"started") && kinds.contains(&"raised"),
        "{kinds:?}"
    );
    assert_eq!(raised["decisions"].as_array().unwrap().len(), 1);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'lead_risk_decision' AND entity_id = $1",
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(audited, 1);
    // The history is append-only.
    let rewrite = sqlx::query("UPDATE lead_risk_events SET cause = 'staff' WHERE lead_id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await;
    assert!(rewrite.is_err());
}

/// QA 2026-10-11 (A-51), owner: a PEP "yes" corrected to "no" keeps T14 (K.o.)
/// for good; staff see that the answer was changed and since when.
#[tokio::test]
async fn a_pep_answer_taken_back_keeps_t14_and_says_since_when() {
    let Some(app) = test_app().await else { return };
    let lead_id = insert_lead(&app, "Nora", &["DE"]).await;
    sqlx::query("INSERT INTO lead_gwg_declarations (lead_id, pep_self) VALUES ($1, true)")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let (status, started) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let t14 = trigger(&started, "T14", "patient").cloned().unwrap();
    assert_eq!(t14["active"], true, "{started}");
    assert_eq!(t14["inactive_since"], Value::Null, "{started}");

    sqlx::query("UPDATE lead_gwg_declarations SET pep_self = false WHERE lead_id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let after = assessment(&app, lead_id).await;
    let t14 = trigger(&after, "T14", "patient")
        .cloned()
        .unwrap_or_else(|| panic!("T14 stays: {after}"));
    assert_eq!(t14["active"], false, "{after}");
    assert!(t14["inactive_since"].is_string(), "{after}");
    assert_eq!(after["level"], 3, "{after}");
    assert_eq!(after["knockout"], true, "{after}");
    // A later read keeps the date of the change.
    let again = assessment(&app, lead_id).await;
    assert_eq!(
        trigger(&again, "T14", "patient").unwrap()["inactive_since"],
        t14["inactive_since"]
    );
}

/// Owner 2026-10-10 (QA): staff qualified the lead before the passport was
/// uploaded, so the assessment started with T12 — the upload withdraws it
/// (the only exception to the ratchet besides T16), records
/// `trigger_withdrawn` and recomputes points and level.
#[tokio::test]
async fn a_valid_identity_document_withdraws_t12() {
    let Some(app) = test_app().await else { return };
    let (status, created) = request(
        &app,
        "POST",
        "/leads",
        &app.pm(),
        Some(json!({ "first_name": "Mia", "last_name": "Muster", "email": format!("mia-{}@example.com", Uuid::new_v4().simple()) })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let user_id: Uuid = created["portal_account"]["user_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let patient = app.bearer(user_id, "patient");
    let path = format!("/me/lead-requests/{lead_id}");
    // A Russian citizen (list 1, 2 points) without a document (T12, 2): level 2.
    sqlx::query("UPDATE leads SET citizenships = '{RU}' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    // Staff start the assessment before the upload (as "Квалифицировать" does).
    let (status, body) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let started = assessment(&app, lead_id).await;
    assert!(trigger(&started, "T12", "patient").is_some(), "{started}");
    assert_eq!(started["points"], 4);
    assert_eq!(started["level"], 2);

    // The lead uploads the passport.
    let (status, _) = request(
        &app,
        "POST",
        &format!("{path}/consent"),
        &patient,
        Some(json!({ "purpose": "lead_inquiry_processing", "version": CONSENT_VERSION, "language": "de" })),
    )
    .await;
    assert!(status.is_success());
    let (status, body) = upload(&app, &format!("{path}/identity-document"), &patient).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // T12 is gone (not merely inactive); T1 alone remains level one. The
    // country questions still wait for answers without raising that score.
    let after = assessment(&app, lead_id).await;
    assert!(trigger(&after, "T12", "patient").is_none(), "{after}");
    assert!(trigger(&after, "T1", "patient").is_some());
    assert_eq!(after["patient_points"], 2);
    assert_eq!(after["points"], 2);
    assert_eq!(after["level"], 1);
    assert_eq!(after["status"], "awaiting_answers", "{after}");
    let withdrawn: Vec<&Value> = after["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["kind"] == "trigger_withdrawn")
        .collect();
    assert_eq!(withdrawn.len(), 1, "{after}");
    assert_eq!(withdrawn[0]["level"], 1);
    assert_eq!(withdrawn[0]["points"], 2);
    assert!(!withdrawn[0]["triggers"].to_string().contains("T12"));
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'lead_risk_trigger_withdrawn' AND entity_id = $1",
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(audited, 1);

    // Staff enter an expired validity: T12 fires again.
    let (status, data) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/identity-document-data"),
        &app.pm(),
        Some(json!({ "id_document_type": "passport", "id_document_number": "AB123456", "id_valid_until": "2020-01-31" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    let expired = assessment(&app, lead_id).await;
    assert!(trigger(&expired, "T12", "patient").is_some(), "{expired}");
    assert_eq!(expired["level"], 2);
    // A validity in the future withdraws it again.
    let (status, data) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/identity-document-data"),
        &app.pm(),
        Some(json!({ "id_document_type": "passport", "id_document_number": "AB123456", "id_valid_until": "2099-01-31" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    let valid = assessment(&app, lead_id).await;
    assert!(trigger(&valid, "T12", "patient").is_none(), "{valid}");
    assert_eq!(valid["level"], 1);
}

/// An unsigned document of the lead (no compliance kind until it is signed).
async fn insert_lead_document(
    app: &TestApp,
    lead_id: Uuid,
    art: &str,
    template: Option<&str>,
) -> Uuid {
    let document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
               id, lead_id, auto_name, original_filename, art, category,
               status, visibility, is_medical, mime_type, generated_template_id,
               version_root_document_id, version_number, uploaded_by
           ) VALUES (
               $1, $2, $3, $3 || '.pdf', $3, 'administrative', 'active', 'internal',
               false, 'application/pdf', $4, $1, 1, $5
           )"#,
    )
    .bind(document_id)
    .bind(lead_id)
    .bind(art)
    .bind(template)
    .bind(app.pm_id)
    .execute(app.pool())
    .await
    .unwrap();
    document_id
}

async fn mark_signed(app: &TestApp, document_id: Uuid, kind: &str) -> (StatusCode, Value) {
    request(
        app,
        "POST",
        &format!("/documents/{document_id}/mark-signed"),
        &app.pm(),
        Some(json!({ "compliance_kind": kind })),
    )
    .await
}

async fn follow_up_answered_at(
    app: &TestApp,
    lead_id: Uuid,
) -> Option<chrono::DateTime<chrono::Utc>> {
    sqlx::query_scalar("SELECT follow_up_answered_at FROM lead_risk_assessments WHERE lead_id = $1")
        .bind(lead_id)
        .fetch_one(app.pool())
        .await
        .unwrap()
}

/// QA 2026-10-10 (V1-a/b, owner decision): while staff decide, the gate holds
/// the lead's documents but never the DSGVO consent — also unsigned, before it
/// has a compliance kind — nor the identity document. And a "request more" of
/// blocks the lead does not answer (V2-a) leaves the lead's sent follow-up sent.
#[tokio::test]
async fn the_gate_never_holds_the_consent_or_the_identity_document() {
    let Some(app) = test_app().await else { return };
    // An Iranian citizen without a document: level 2, held.
    let lead_id = insert_lead(&app, "Ben", &["IR"]).await;
    assert!(held(&qualify(&app, lead_id).await));
    assert_eq!(assessment(&app, lead_id).await["level"], 2);

    let patient_form = insert_lead_document(
        &app,
        lead_id,
        "lead_self_disclosure",
        Some("lead_self_disclosure"),
    )
    .await;
    assert!(held(&mark_signed(&app, patient_form, "other").await));
    let consent =
        insert_lead_document(&app, lead_id, "privacy_consents", Some("privacy_consents")).await;
    let response = mark_signed(&app, consent, "dsgvo").await;
    // Not held by the gate: the handler wants the signed scan or a QES of the
    // generated consent as proof (owner decision 2026-10-11).
    assert!(!held(&response), "{}", response.1);
    assert_eq!(response.0, StatusCode::CONFLICT, "{}", response.1);
    assert_eq!(response.1["error"], "signature_evidence_required");
    let identity = insert_lead_document(&app, lead_id, "passport", None).await;
    // QA 2026-10-31: no confirmation of an ID without the data read from it.
    let response = mark_signed(&app, identity, "identity").await;
    assert_eq!(
        response.0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        response.1
    );
    assert_eq!(response.1["code"], "representative_details_incomplete");
    assert!(
        response.1["missing"]
            .as_array()
            .unwrap()
            .contains(&json!("patient_id_document_number")),
        "{}",
        response.1
    );
    sqlx::query(
        r#"INSERT INTO lead_gwg_declarations
               (lead_id, id_document_type, id_document_number, id_issuing_authority,
                id_issuing_country, id_valid_until)
           VALUES ($1, 'passport', 'SYN12345', 'Synthetic office', 'DE', '2040-01-01')
           ON CONFLICT (lead_id) DO UPDATE SET
               id_document_type = 'passport', id_document_number = 'SYN12345',
               id_issuing_authority = 'Synthetic office', id_issuing_country = 'DE',
               id_valid_until = '2040-01-01'"#,
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    let response = mark_signed(&app, identity, "identity").await;
    assert_eq!(response.0, StatusCode::OK, "{}", response.1);
    // The others stay held.
    assert!(held(&qualify(&app, lead_id).await));

    // The lead sent the follow-up; staff request blocks of the payer's link only.
    sqlx::query(
        "UPDATE lead_risk_assessments SET follow_up_answered_at = now() WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    let (status, body) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "request_more", "reason": "The payer states the funds", "blocks": ["D", "E"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(follow_up_answered_at(&app, lead_id).await.is_some());
    // A cabinet block that still misses something: the lead answers again.
    let (status, body) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "request_more", "reason": "Please state the payment route", "blocks": ["C"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(follow_up_answered_at(&app, lead_id).await.is_none());
}

#[tokio::test]
async fn the_wizard_reads_the_configured_country_lists() {
    let Some(app) = test_app().await else { return };
    let (status, config) = request(&app, "GET", "/compliance/risk-config", &app.ceo(), None).await;
    assert_eq!(status, StatusCode::OK, "{config}");
    // The staff who edit leads read only the two lists, not the configuration.
    for auth in [app.pm(), app.sales()] {
        let (status, lists) = request(&app, "GET", "/compliance/risk-countries", &auth, None).await;
        assert_eq!(status, StatusCode::OK, "{lists}");
        assert_eq!(lists["high_risk"], config["list_1"], "{lists}");
        assert_eq!(lists["blacklist"], config["list_2"], "{lists}");
        assert!(lists.get("reviewers").is_none(), "{lists}");
        assert!(lists.get("points").is_none(), "{lists}");
    }
}

/// A level-3 release / reject proposal as recorded before 2026-10-25
/// (`four_eyes` NULL), on the lead's current fingerprint, by the CEO.
async fn legacy_proposal(app: &TestApp, lead: Uuid, decision: &str) -> Uuid {
    let print: String =
        sqlx::query_scalar("SELECT fingerprint FROM lead_risk_assessments WHERE lead_id = $1")
            .bind(lead)
            .fetch_one(app.pool())
            .await
            .unwrap();
    sqlx::query_scalar(
        r#"INSERT INTO lead_risk_decisions
               (lead_id, decision, reason, level, fingerprint, decided_by, four_eyes)
           VALUES ($1, $2, 'Proposal from before the rule change', 3, $3, $4, NULL)
           RETURNING id"#,
    )
    .bind(lead)
    .bind(decision)
    .bind(print)
    .bind(app.ceo_id)
    .fetch_one(app.pool())
    .await
    .unwrap()
}

/// Owner decision 2026-10-25: no four eyes at level 3. One reviewer (the CEO
/// or a named deputy) releases or rejects at once, with a mandatory reason; a
/// proposal recorded before that decision can still be confirmed or withdrawn
/// by any reviewer, the proposer included.
#[tokio::test]
async fn level_three_is_decided_by_one_reviewer() {
    let Some(app) = test_app().await else { return };
    // The CEO names the patient manager a deputy reviewer; Sales cannot be one.
    let (status, config) = request(&app, "GET", "/compliance/risk-config", &app.ceo(), None).await;
    assert_eq!(status, StatusCode::OK, "{config}");
    assert_eq!(config["level_3_from"], 9);
    // Without deputies only CEO accounts may decide: counted as such, not as deputies.
    assert_eq!(config["reviewers_deputies"], 0, "{config}");
    let ceo_accounts = config["reviewers_ceo"].as_u64().unwrap();
    assert!(ceo_accounts >= 1, "{config}");
    assert_eq!(config["reviewers_available"], ceo_accounts, "{config}");
    let mut wrong = config.clone();
    wrong["reviewers"] = json!([app.sales_id]);
    let (status, body) = request(
        &app,
        "PUT",
        "/compliance/risk-config",
        &app.ceo(),
        Some(wrong),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, _) = request(
        &app,
        "PUT",
        "/compliance/risk-config",
        &app.pm(),
        Some(config.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let mut deputies = config.clone();
    deputies["reviewers"] = json!([app.pm_id]);
    let (status, stored) = request(
        &app,
        "PUT",
        "/compliance/risk-config",
        &app.ceo(),
        Some(deputies),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{stored}");
    assert_eq!(stored["version"], config["version"].as_i64().unwrap() + 1);
    assert_eq!(stored["reviewers"], json!([app.pm_id]));
    assert!(stored["reviewers_available"].as_u64().unwrap() >= 2);
    assert_eq!(stored["reviewers_deputies"], 1, "{stored}");
    // Other tests of the suite may add CEO accounts meanwhile.
    assert!(
        stored["reviewers_ceo"].as_u64().unwrap() >= ceo_accounts,
        "{stored}"
    );

    // A PEP (the lead's own "yes") is a knock-out: level 3.
    let lead_id = insert_lead(&app, "Ben", &["DE"]).await;
    sqlx::query("INSERT INTO lead_gwg_declarations (lead_id, pep_self) VALUES ($1, true)")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let (status, restarted) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restarted}");
    assert_eq!(restarted["level"], 3);
    assert_eq!(restarted["knockout"], true);
    assert_eq!(restarted["four_eyes_required"], false);
    assert!(held(&qualify(&app, lead_id).await));

    // The reason is mandatory at level 3 too.
    for reason in ["", "   ", "too short"] {
        let (status, body) = decide(
            &app,
            &app.ceo(),
            lead_id,
            json!({ "decision": "release", "reason": reason }),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["code"], "reason_required", "{body}");
    }
    let (status, body) = decide(&app, &app.ceo(), lead_id, json!({ "decision": "release" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "reason_required", "{body}");
    assert!(held(&qualify(&app, lead_id).await));

    // The CEO releases: effective at once, no proposal, the lead qualifies.
    let (status, released) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "release", "reason": "Former local councillor, checked sources" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{released}");
    assert_eq!(released["status"], "released", "{released}");
    assert_eq!(released["level"], 3, "{released}");
    assert!(released["pending_proposal"].is_null(), "{released}");
    assert_eq!(released["can_confirm"], false, "{released}");
    assert_eq!(released["can_withdraw"], false, "{released}");
    let decision = &released["decisions"].as_array().unwrap()[0];
    assert_eq!(decision["kind"], "decision", "{released}");
    assert!(decision["proposal_state"].is_null(), "{released}");
    let (status, qualified) = qualify(&app, lead_id).await;
    assert!(!held(&(status, qualified.clone())), "{qualified}");
    // The row and the audit say: a single reviewer's decision at level 3.
    let four_eyes: Option<bool> =
        sqlx::query_scalar("SELECT four_eyes FROM lead_risk_decisions WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(app.pool())
            .await
            .unwrap();
    assert_eq!(four_eyes, Some(false));
    let audit: Value = sqlx::query_scalar(
        "SELECT context FROM audit_log WHERE action = 'lead_risk_decision' AND entity_id = $1",
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(audit["level"], 3, "{audit}");
    assert_eq!(audit["four_eyes"], false, "{audit}");
    assert_eq!(audit["decision"], "release", "{audit}");

    // A deputy rejects a sanctions-link lead at once; the gate keeps holding it.
    let other = insert_lead(&app, "Mia", &["DE"]).await;
    sqlx::query("INSERT INTO lead_gwg_declarations (lead_id, sanctions_links) VALUES ($1, true)")
        .bind(other)
        .execute(app.pool())
        .await
        .unwrap();
    assert!(held(&qualify(&app, other).await));
    let (status, rejected) = decide(
        &app,
        &app.pm(),
        other,
        json!({ "decision": "reject", "reason": "Business ties to a listed company" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{rejected}");
    assert_eq!(rejected["status"], "rejected", "{rejected}");
    assert_eq!(rejected["level"], 3, "{rejected}");
    assert!(rejected["pending_proposal"].is_null(), "{rejected}");
    assert!(held(&qualify(&app, other).await));

    // A proposal recorded before 2026-10-25 (`four_eyes` NULL) is not stranded.
    let pending_lead = insert_lead(&app, "Lea", &["DE"]).await;
    sqlx::query("INSERT INTO lead_gwg_declarations (lead_id, pep_self) VALUES ($1, true)")
        .bind(pending_lead)
        .execute(app.pool())
        .await
        .unwrap();
    assert!(held(&qualify(&app, pending_lead).await));
    let proposal_id = legacy_proposal(&app, pending_lead, "release").await;
    let (status, shown) = request(
        &app,
        "GET",
        &format!("/leads/{pending_lead}/risk-assessment"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    assert_eq!(shown["status"], "proposed", "{shown}");
    assert_eq!(
        shown["pending_proposal"]["id"],
        json!(proposal_id),
        "{shown}"
    );
    // The proposer may confirm it now.
    assert_eq!(shown["can_confirm"], true, "{shown}");
    assert_eq!(shown["can_withdraw"], true, "{shown}");
    // A new decision waits until the old proposal is settled.
    let (status, body) = decide(
        &app,
        &app.pm(),
        pending_lead,
        json!({ "decision": "reject", "reason": "Second opinion: refuse the client" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "proposal_pending", "{body}");
    let (status, confirmed) = request(
        &app,
        "POST",
        &format!("/leads/{pending_lead}/risk-assessment/decisions/{proposal_id}/confirm"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{confirmed}");
    assert_eq!(confirmed["status"], "released", "{confirmed}");
    assert!(confirmed["pending_proposal"].is_null(), "{confirmed}");
    assert!(!held(&qualify(&app, pending_lead).await));

    // Another reviewer than the proposer withdraws an old proposal.
    let withdraw_lead = insert_lead(&app, "Tom", &["DE"]).await;
    sqlx::query("INSERT INTO lead_gwg_declarations (lead_id, pep_self) VALUES ($1, true)")
        .bind(withdraw_lead)
        .execute(app.pool())
        .await
        .unwrap();
    assert!(held(&qualify(&app, withdraw_lead).await));
    let proposal_id = legacy_proposal(&app, withdraw_lead, "reject").await;
    let (status, withdrawn) = request(
        &app,
        "POST",
        &format!("/leads/{withdraw_lead}/risk-assessment/decisions/{proposal_id}/withdraw"),
        &app.pm(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{withdrawn}");
    assert!(withdrawn["pending_proposal"].is_null(), "{withdrawn}");
    assert_ne!(withdrawn["status"], "proposed", "{withdrawn}");
    let (status, queue) = request(&app, "GET", "/compliance/risk-reviews", &app.ceo(), None).await;
    assert_eq!(status, StatusCode::OK, "{queue}");
    let item = queue["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["lead_id"] == json!(withdraw_lead))
        .cloned()
        .unwrap_or_else(|| panic!("{queue}"));
    assert!(item["pending_proposal"].is_null(), "{item}");
    let (status, _) = request(&app, "GET", "/compliance/risk-reviews", &app.sales(), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// Every key of a JSON value, recursively.
fn keys(value: &Value, into: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                into.push(key.clone());
                keys(value, into);
            }
        }
        Value::Array(items) => {
            for item in items {
                keys(item, into);
            }
        }
        _ => {}
    }
}

#[tokio::test]
async fn the_cabinet_sees_neutral_follow_up_blocks_only() {
    let Some(app) = test_app().await else { return };
    let (status, created) = request(
        &app,
        "POST",
        "/leads",
        &app.pm(),
        Some(json!({ "first_name": "Anna", "last_name": "Muster", "email": format!("anna-{}@example.com", Uuid::new_v4().simple()) })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let user_id: Uuid = created["portal_account"]["user_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let patient = app.bearer(user_id, "patient");
    let path = format!("/me/lead-requests/{lead_id}");

    // Before the submit nothing is scored, the cabinet sees nothing to add.
    let (status, request_object) = request(&app, "GET", &path, &patient, None).await;
    assert_eq!(status, StatusCode::OK, "{request_object}");
    assert_eq!(request_object["follow_up"]["required"], false);
    assert_eq!(request_object["review_notice"], false);
    assert!(request_object.get("enhanced_check").is_none());
    assert!(request_object.get("extra_questions").is_none());
    // The reason of the request is optional since 2026-10-19 (owner).
    assert!(
        !request_object["progress"]["missing_by_step"]["documents"]
            .as_array()
            .unwrap()
            .contains(&json!("request_reason")),
        "{request_object}"
    );
    assert!(
        !request_object["progress"]["missing_for_submit"]
            .as_array()
            .unwrap()
            .contains(&json!("request_reason")),
        "{request_object}"
    );
    assert_eq!(stored_rows(&app, lead_id).await, 0);

    // A representative's identity data are staff's: 422 staff_only (the
    // lead's own document data are the lead's since 2026-11-10).
    let (status, body) = request(
        &app,
        "POST",
        &format!("{path}/identification"),
        &patient,
        Some(json!({ "rep1_id_document_number": "AB123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "staff_only");
    assert_eq!(body["field"], "rep1_id_document_number");

    // The concern contains health data and requires the current consent.
    let (status, body) = request(
        &app,
        "POST",
        &format!("{path}/consent"),
        &patient,
        Some(json!({
            "purpose": "health_data_processing",
            "version": "2026-11-02",
            "language": "de"
        })),
    )
    .await;
    assert!(
        status == StatusCode::CREATED || status == StatusCode::OK,
        "{body}"
    );

    // The lead's reason of the request is the lead's own text.
    let (status, body) = request(
        &app,
        "POST",
        &format!("{path}/identification"),
        &patient,
        Some(json!({ "request_reason": "Zweitmeinung zur Knie-OP" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["identification"]["request_reason"],
        "Zweitmeinung zur Knie-OP"
    );
    // The own document data are shown (empty here), never required to send.
    assert!(body["identification"]["id_document_number"].is_null());
    assert!(
        !body["progress"]["missing_for_submit"]
            .as_array()
            .unwrap()
            .contains(&json!("request_reason"))
    );

    // An Iranian citizen without a document: staff start the assessment.
    sqlx::query("UPDATE leads SET citizenships = '{IR}' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let (status, _) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The first-submission preview deliberately excludes I: the identity
    // document is still required on the base form, rather than shown twice.
    let (status, preview) = request(&app, "GET", &path, &patient, None).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["follow_up"]["before_submit"], true, "{preview}");
    assert_eq!(
        preview["follow_up"]["blocks"],
        json!(["A", "F", "K", "L"]),
        "{preview}"
    );
    assert!(
        preview["follow_up"]["missing"].get("I").is_none(),
        "{preview}"
    );
    assert!(
        preview["progress"]["missing_for_submit"]
            .as_array()
            .unwrap()
            .contains(&json!("id_document_upload")),
        "{preview}"
    );
    // Who pays is part of the base form.
    let (status, body) = request(
        &app,
        "POST",
        &format!("{path}/payer"),
        &patient,
        Some(json!({ "payer_kind": "self" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // From here this fixture represents an already submitted base form and
    // tests the stored assessment, including its identity follow-up.
    // The server stamps its changes with a time that never steps back
    // (`portal_update_time`): after a clock correction (WSL, NTP) it runs
    // ahead of `clock_timestamp()`, so the send is never older than the
    // changes before it, as the server's own send guarantees.
    sqlx::query(
        "UPDATE leads SET portal_submitted_at = GREATEST(
             clock_timestamp(),
             (SELECT max((f.value->>'at')::timestamptz)
              FROM jsonb_each(portal_field_updates) f
              WHERE f.value ? 'at'))
         WHERE id = $1",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    let (status, request_object) = request(&app, "GET", &path, &patient, None).await;
    assert_eq!(status, StatusCode::OK);
    let follow_up = &request_object["follow_up"];
    assert_eq!(follow_up["required"], true, "{follow_up}");
    assert_eq!(follow_up["before_submit"], false, "{follow_up}");
    // Level 2 also opens the birth data (K) and the legal questions (L), owner 2026-10-09,
    // and the source of funds (A), QA 2026-10-10.
    assert_eq!(follow_up["blocks"], json!(["A", "F", "I", "K", "L"]));
    assert_eq!(
        follow_up["missing"]["F"],
        json!(["residence_since", "stay_reason"])
    );
    assert_eq!(follow_up["missing"]["I"], json!(["id_document_upload"]));
    // No points, level, triggers, reasons or decisions anywhere (P2).
    let mut all_keys = Vec::new();
    keys(&request_object, &mut all_keys);
    for forbidden in [
        "points",
        "patient_points",
        "payer_points",
        "level",
        "check_level",
        "triggers",
        "trigger",
        "knockout",
        "risk",
        "risk_assessment",
        "decision",
        "decisions",
        "reasons",
        "check_reasons",
    ] {
        assert!(
            !all_keys.iter().any(|key| key == forbidden),
            "the cabinet must not see `{forbidden}`"
        );
    }
    let text = request_object.to_string();
    for word in ["list_2", "knock", "review_required", "awaiting_answers"] {
        assert!(!text.contains(word), "{word}");
    }

    // Answers: F first; the follow-up cannot be sent while I misses the upload.
    let (status, _) = request(
        &app,
        "POST",
        &format!("{path}/identification"),
        &patient,
        Some(json!({
            "residence_since": "2019",
            "stay_reason": "work",
            "birth_place": "Kyiv",
            "birth_country": "UA",
            "pep_self": false,
            "pep_related": false,
            "sanctions_links": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Block L also asks the own economic interest (with who pays).
    let (status, _) = request(
        &app,
        "POST",
        &format!("{path}/payer"),
        &patient,
        Some(json!({ "payer_kind": "self", "acts_on_own_account": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Block A: the source of funds (after who pays); the proof follows after the consent.
    let (status, body) = request(
        &app,
        "POST",
        &format!("{path}/enhanced-details"),
        &patient,
        Some(json!({
            "funds_source": "income",
            "funds_description": "Gehalt",
            "occupation": "Lehrerin",
            "sector": "Bildung"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = request(
        &app,
        "POST",
        &format!("{path}/follow-up/submit"),
        &patient,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "follow_up_incomplete");
    // K and L were answered above; the uploads of A and I are still open.
    assert_eq!(
        body["missing"],
        json!({ "A": ["funds_proof_upload"], "I": ["id_document_upload"] })
    );

    let (status, _) = request(
        &app,
        "POST",
        &format!("{path}/consent"),
        &patient,
        Some(json!({ "purpose": "lead_inquiry_processing", "version": CONSENT_VERSION, "language": "de" })),
    )
    .await;
    assert!(status.is_success());
    let (status, body) = upload(&app, &format!("{path}/identity-document"), &patient).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = upload(&app, &format!("{path}/funds-proof"), &patient).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, sent) = request(
        &app,
        "POST",
        &format!("{path}/follow-up/submit"),
        &patient,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert!(sent["follow_up"]["answered_at"].is_string(), "{sent}");
    // The client sent it: no staff send for the client.
    assert_eq!(
        assessment(&app, lead_id).await["follow_up_answered_by_staff"],
        false
    );
    // The answers of the blocks (birth data, legal questions, own economic
    // interest) went with them: none marks the base form as changed after
    // the submit (live check 2026-10-24: block B's answers asked to send the
    // whole request again).
    let changed_after_submit: Vec<String> = sqlx::query_scalar(
        "SELECT f.key FROM leads l, jsonb_each(l.portal_field_updates) f
         WHERE l.id = $1 AND (f.value->>'at')::timestamptz > l.portal_submitted_at
         ORDER BY f.key",
    )
    .bind(lead_id)
    .fetch_all(app.pool())
    .await
    .unwrap();
    assert_eq!(changed_after_submit, vec!["enhanced_details", "statements"]);

    // Staff: the blocks are answered, the lead waits for the review.
    let staff = assessment(&app, lead_id).await;
    assert_eq!(staff["status"], "review_required", "{staff}");
    assert!(staff["follow_up_answered_at"].is_string());
    assert_eq!(staff["blocks"]["F"]["answered"], true);
    // Staff enter the document data (a past validity is accepted: T12).
    let (status, data) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/identity-document-data"),
        &app.pm(),
        Some(json!({ "id_document_type": "passport", "id_document_number": "AB123456", "id_valid_until": "2020-01-31" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    assert_eq!(data["id_data_entered_by_name"], "Paula Manager");
    // Block I asks a new copy: the old one is no answer and is not listed there
    // (QA 2026-10-10), the step "document" keeps it.
    let (_, request_object) = request(&app, "GET", &path, &patient, None).await;
    let follow_up = &request_object["follow_up"];
    assert!(
        follow_up["blocks"]
            .as_array()
            .unwrap()
            .contains(&json!("I")),
        "{follow_up}"
    );
    assert_eq!(follow_up["missing"]["I"], json!(["id_document_upload"]));
    assert_eq!(follow_up["identity_documents"], json!([]), "{follow_up}");
    assert!(follow_up.get("identity_since").is_none());
    assert_eq!(
        request_object["identity_documents"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // The old copy is listed as refused, with a reason about the document
    // only (F-G4, DEV QA 2026-10-25).
    let expired_copy = request_object["identity_documents"][0]["id"].clone();
    assert_eq!(
        follow_up["refused_identity_documents"],
        json!([{
            "document_id": expired_copy,
            "file_name": request_object["identity_documents"][0]["file_name"],
            "reason": "expired",
            "representative_id": null,
        }]),
        "{follow_up}"
    );
    let (status, body) = upload(&app, &format!("{path}/identity-document"), &patient).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    // The new copy answers the block: it closes. It replaces the expired copy
    // (withdrawn, F-G4), so the step "document" lists the new one only.
    let (_, request_object) = request(&app, "GET", &path, &patient, None).await;
    let follow_up = &request_object["follow_up"];
    assert!(
        !follow_up["blocks"]
            .as_array()
            .unwrap()
            .contains(&json!("I")),
        "{follow_up}"
    );
    assert_eq!(follow_up["refused_identity_documents"], json!([]));
    assert_eq!(
        request_object["identity_documents"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_ne!(request_object["identity_documents"][0]["id"], expired_copy);
    // Requested by staff, the block stays open and lists the new copy only.
    let (status, body) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "request_more", "reason": "Please upload the new passport", "blocks": ["I"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, request_object) = request(&app, "GET", &path, &patient, None).await;
    let follow_up = &request_object["follow_up"];
    assert_eq!(follow_up["missing"]["I"], json!([]), "{follow_up}");
    assert_eq!(
        follow_up["identity_documents"].as_array().unwrap().len(),
        1,
        "{follow_up}"
    );
    // The reason of the request is medical: staff with medical access only.
    let (status, intake) = request(
        &app,
        "GET",
        &format!("/leads/{lead_id}/portal-intake"),
        &app.pm(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    assert_eq!(
        intake["patient_request_reason"]["text"],
        "Zweitmeinung zur Knie-OP"
    );
    assert_eq!(intake["identification"]["residence_since"], "2019");
    let (status, intake) = request(
        &app,
        "GET",
        &format!("/leads/{lead_id}/portal-intake"),
        &app.sales(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    assert!(intake["patient_request_reason"].is_null());

    // After the release the cabinet has nothing more to add.
    let (status, _) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "release", "reason": "Residence and identity are plausible" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, request_object) = request(&app, "GET", &path, &patient, None).await;
    assert_eq!(request_object["follow_up"]["required"], false);
    assert_eq!(request_object["follow_up"]["blocks"], json!([]));
}

/// A parent staff named in the wizard has no representative row until
/// somebody stores one: the document data staff enter for that parent create
/// the row instead of answering 404 (Linda Testova, DEV 2026-10-22: the
/// parent's GwG sheet kept asking for the document data).
#[tokio::test]
async fn staff_store_the_document_data_of_a_parent_without_a_row() {
    let Some(app) = test_app().await else {
        return;
    };
    let parent_id = Uuid::new_v4();
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, date_of_birth, citizenships, country,
                              email, created_by, trusted_contacts)
           VALUES ('Mia', 'Muster', '2014-03-05', '{UA}', 'UA', $1, $2, $3)
           RETURNING id"#,
    )
    .bind(format!("lead-{}@example.com", Uuid::new_v4().simple()))
    .bind(app.pm_id)
    .bind(json!([{
        "id": parent_id,
        "name": "Anna Muster",
        "relation": "parent",
        "email": format!("parent-{}@example.com", Uuid::new_v4().simple()),
        "birth_date": "1980-04-02"
    }]))
    .fetch_one(app.pool())
    .await
    .unwrap();
    let rows_before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM lead_representatives WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(app.pool())
            .await
            .unwrap();
    assert_eq!(rows_before, 0);

    let (status, data) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/representatives/{parent_id}/identity-document-data"),
        &app.pm(),
        Some(json!({
            "id_document_type": "passport",
            "id_document_number": "FX123456",
            "id_issuing_authority": "Passamt 8031",
            "id_issuing_country": "UA",
            "id_valid_until": "2099-01-31"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    let stored: (String, String, String, String, String) = sqlx::query_as(
        r#"SELECT role, id_document_type, id_document_number, id_issuing_country,
                  to_char(id_valid_until, 'YYYY-MM-DD')
           FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2"#,
    )
    .bind(lead_id)
    .bind(parent_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(
        stored,
        (
            "legal_representative".to_string(),
            "passport".to_string(),
            "FX123456".to_string(),
            "UA".to_string(),
            "2099-01-31".to_string()
        )
    );

    // Somebody who does not act for the lead stays unknown.
    let (status, _) = request(
        &app,
        "PUT",
        &format!(
            "/leads/{lead_id}/representatives/{}/identity-document-data",
            Uuid::new_v4()
        ),
        &app.pm(),
        Some(json!({ "id_document_number": "XX12345" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // DEV 2026-10-22: a full body is stored whole, normalised, and the row's
    // `updated_at` follows; a body that breaks the rules stores nothing.
    let before: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT updated_at FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2",
    )
    .bind(lead_id)
    .bind(parent_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    let (status, data) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/representatives/{parent_id}/identity-document-data"),
        &app.pm(),
        Some(json!({
            "id_document_type": "passport",
            "id_document_number": " fx 765 4321 ",
            "id_issuing_authority": "Bürgeramt Mitte",
            "id_issuing_country": "Ukraine",
            "id_issued_on": "2021-10-21",
            "id_valid_until": "2031-10-20",
            "id_document_unreadable": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    assert_eq!(data["id_document_number"], "FX 765 4321");
    assert_eq!(data["id_issuing_authority"], "Bürgeramt Mitte");
    assert_eq!(data["id_issuing_country"], "UA");
    let stored: (String, String, String, chrono::DateTime<chrono::Utc>) = sqlx::query_as(
        r#"SELECT id_document_number, id_issuing_authority, id_issuing_country, updated_at
           FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2"#,
    )
    .bind(lead_id)
    .bind(parent_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(
        (stored.0.as_str(), stored.1.as_str(), stored.2.as_str()),
        ("FX 765 4321", "Bürgeramt Mitte", "UA")
    );
    assert!(stored.3 > before);
    for (body, code, field) in [
        (
            json!({ "id_document_number": "AB1" }),
            "id_document_number_too_short",
            "id_document_number",
        ),
        (
            json!({ "id_valid_until": "2020-01-01" }),
            "id_valid_until_before_issue",
            "id_valid_until",
        ),
        (
            json!({ "id_issued_on": "1979-01-01" }),
            "id_issued_on_before_birth",
            "id_issued_on",
        ),
    ] {
        let (status, refusal) = request(
            &app,
            "PUT",
            &format!("/leads/{lead_id}/representatives/{parent_id}/identity-document-data"),
            &app.pm(),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refusal}");
        assert_eq!(
            (refusal["code"].as_str(), refusal["field"].as_str()),
            (Some(code), Some(field))
        );
    }
    let number: String = sqlx::query_scalar(
        "SELECT id_document_number FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2",
    )
    .bind(lead_id)
    .bind(parent_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(number, "FX 765 4321");
}

/// A deleted lead was anonymised (its declaration row removed): a wizard left
/// open on it cannot put the identity document data back (GDPR Art. 17).
#[tokio::test]
async fn a_deleted_lead_takes_no_identity_document_data() {
    let Some(app) = test_app().await else { return };
    let lead_id = insert_lead(&app, "Geloescht", &["DE"]).await;
    sqlx::query("UPDATE leads SET qualification_status = 'deleted' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    sqlx::query("DELETE FROM lead_gwg_declarations WHERE lead_id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let (status, data) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/identity-document-data"),
        &app.pm(),
        Some(json!({ "id_document_type": "passport", "id_document_number": "AB123456", "id_valid_until": "2099-01-31" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{data}");
    let rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM lead_gwg_declarations WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(app.pool())
            .await
            .unwrap();
    assert_eq!(rows, 0);
}

/// QA 2026-10-25, R-4: the parent's ID-document data entered after the CEO
/// release raise no trigger, so the release stays and the next paper
/// signature is not refused with `risk_review_required`.
#[tokio::test]
async fn a_parents_document_data_entered_after_the_release_keep_it() {
    let Some(app) = test_app().await else {
        return;
    };
    let parent_id = Uuid::new_v4();
    // A minor whose mother is an Iranian citizen (list 2): level 2.
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, date_of_birth, citizenships, country,
                              email, created_by, trusted_contacts)
           VALUES ('Lena', 'Kindrisk', '2016-03-05', '{DE}', 'DE', $1, $2, $3)
           RETURNING id"#,
    )
    .bind(format!("lead-{}@example.com", Uuid::new_v4().simple()))
    .bind(app.pm_id)
    .bind(json!([{
        "id": parent_id,
        "name": "Olga Kindrisk",
        "relation": "mother",
        "email": format!("parent-{}@example.com", Uuid::new_v4().simple()),
        "birth_date": "1988-02-02",
        "citizenships": ["IR"]
    }]))
    .fetch_one(app.pool())
    .await
    .unwrap();
    // The only parent receives the invoices: her data count for the risk
    // (owner 2026-11-02).
    sqlx::query(
        "INSERT INTO lead_invoice_recipients (lead_id, recipient, recipient_is_payer)
         VALUES ($1, 'self', false)",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    assert!(held(&qualify(&app, lead_id).await));
    let started = assessment(&app, lead_id).await;
    assert!(started["level"].as_i64().unwrap() >= 2, "{started}");
    assert!(
        trigger(&started, "T1", "representative").is_some(),
        "{started}"
    );
    let (status, released) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "release", "reason": "Mother's residence and identity checked in person" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{released}");
    assert_eq!(released["status"], "released");
    let released_at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(app.pool())
        .await
        .unwrap();

    let (status, data) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/representatives/{parent_id}/identity-document-data"),
        &app.pm(),
        Some(json!({
            "id_document_type": "passport",
            "id_document_number": "P7654321",
            "id_issuing_authority": "Passamt Teheran",
            "id_issuing_country": "IR",
            "id_issued_on": "2020-01-10",
            "id_valid_until": "2030-01-09"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    let after = assessment(&app, lead_id).await;
    assert_eq!(after["status"], "released", "{after}");
    assert!(!held(&qualify(&app, lead_id).await));
    // No silent "status" event of a voided release either.
    let voided: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM lead_risk_events WHERE lead_id = $1 AND kind = 'status' AND status <> 'released' AND at > $2",
    )
    .bind(lead_id)
    .bind(released_at)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(voided, 0);
}

/// QA 2026-10-25, R-10: block E of a paying organisation counts the legal
/// form and the reason of the payment the lead gave in the cabinet (the
/// payer link shows them as its defaults); only the organisation's own send
/// is still missing.
#[tokio::test]
async fn block_e_reads_the_organisations_answers_from_the_cabinet() {
    let Some(app) = test_app().await else {
        return;
    };
    let lead_id = insert_lead(&app, "Olena", &["DE"]).await;
    // A company seated in Iran pays: T4 + T6 (black list) + T7, level 2.
    sqlx::query(
        r#"INSERT INTO lead_payer_declarations
               (lead_id, payer_kind, payer_type, organisation_name, country,
                organisation_legal_form)
           VALUES ($1, 'third_party', 'company', 'Teheran Trading', 'IR', 'Private Joint Stock')"#,
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO lead_gwg_declarations (lead_id, payment_background) VALUES ($1, 'Arbeitgeber übernimmt die Behandlung')",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    assert!(held(&qualify(&app, lead_id).await));
    let started = assessment(&app, lead_id).await;
    assert!(started["level"].as_i64().unwrap() >= 2, "{started}");
    let block = &started["blocks"]["E"];
    assert_eq!(block["open"], true, "{started}");
    let missing: Vec<&str> = block["missing"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(!missing.contains(&"legal_form"), "{block}");
    assert!(!missing.contains(&"payment_reason"), "{block}");

    // Without the cabinet's answers both are missing, as before.
    sqlx::query(
        "UPDATE lead_payer_declarations SET organisation_legal_form = NULL WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    sqlx::query("UPDATE lead_gwg_declarations SET payment_background = NULL WHERE lead_id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let emptied = assessment(&app, lead_id).await;
    let missing: Vec<&str> = emptied["blocks"]["E"]["missing"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        missing.contains(&"legal_form") && missing.contains(&"payment_reason"),
        "{emptied}"
    );
}

/// The withdrawal of a refused copy that a new copy replaced, as stored.
async fn replaced_copy(app: &TestApp, document_id: &Value) -> (bool, String, bool, Value) {
    let document_id: Uuid = document_id.as_str().unwrap().parse().unwrap();
    let (withdrawn, status, file_deleted): (bool, String, bool) = sqlx::query_as(
        r#"SELECT u.withdrawn_at IS NOT NULL, d.status, d.file_deleted_at IS NOT NULL
           FROM lead_portal_uploads u JOIN documents d ON d.id = u.document_id
           WHERE u.document_id = $1"#,
    )
    .bind(document_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    let audit: Value = sqlx::query_scalar(
        "SELECT context FROM audit_log WHERE action = 'lead_portal_withdraw_document' AND entity_id = $1",
    )
    .bind(document_id)
    .fetch_optional(app.pool())
    .await
    .unwrap()
    .unwrap_or(Value::Null);
    (withdrawn, status, file_deleted, audit)
}

/// F-G4 (DEV QA 2026-10-25): staff mark the lead's scan unreadable; the
/// cabinet lists it as refused with the reason; the new scan replaces it —
/// the old one is withdrawn and archived (audit kept), staff see one current
/// scan and the mark is cleared. A scan staff accepted is never replaced. The
/// same for a representative's scan.
#[tokio::test]
async fn a_new_scan_replaces_the_refused_copy_of_the_identity_document() {
    let Some(app) = test_app().await else { return };
    let (status, created) = request(
        &app,
        "POST",
        "/leads",
        &app.pm(),
        Some(json!({ "first_name": "Ida", "last_name": "Muster", "email": format!("ida-{}@example.com", Uuid::new_v4().simple()) })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let user_id: Uuid = created["portal_account"]["user_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let patient = app.bearer(user_id, "patient");
    let path = format!("/me/lead-requests/{lead_id}");
    let (status, _) = request(
        &app,
        "POST",
        &format!("{path}/consent"),
        &patient,
        Some(json!({ "purpose": "lead_inquiry_processing", "version": CONSENT_VERSION, "language": "de" })),
    )
    .await;
    assert!(status.is_success());
    let (status, body) = upload(&app, &format!("{path}/identity-document"), &patient).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["follow_up"]["refused_identity_documents"], json!([]));
    let first = body["identity_documents"][0]["id"].clone();

    // Staff mark the scan unreadable: the cabinet lists it as refused.
    let (status, data) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/identity-document-data"),
        &app.pm(),
        Some(json!({ "id_document_unreadable": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    let (status, before) = request(&app, "GET", &path, &patient, None).await;
    assert_eq!(status, StatusCode::OK, "{before}");
    assert_eq!(
        before["follow_up"]["refused_identity_documents"],
        json!([{
            "document_id": first,
            "file_name": "pass.pdf",
            "reason": "unreadable",
            "representative_id": null,
        }]),
        "{before}"
    );

    // The new scan replaces it.
    let (status, after) = upload(&app, &format!("{path}/identity-document"), &patient).await;
    assert_eq!(status, StatusCode::CREATED, "{after}");
    assert_eq!(after["follow_up"]["refused_identity_documents"], json!([]));
    let current = after["identity_documents"].as_array().unwrap();
    assert_eq!(current.len(), 1, "{after}");
    let second = current[0]["id"].clone();
    assert_ne!(second, first);
    assert_eq!(
        current[0]["reviewed"], false,
        "the new scan waits for review"
    );
    let (withdrawn, status, file_deleted, audit) = replaced_copy(&app, &first).await;
    assert!(withdrawn && file_deleted);
    assert_eq!(status, "archived");
    assert_eq!(audit["refusal"], "unreadable", "{audit}");
    assert_eq!(audit["replaced_by_document_id"], second, "{audit}");
    assert_eq!(audit["kind"], "identity", "{audit}");
    assert_eq!(audit["id_document_unreadable_cleared"], true, "{audit}");
    let unreadable: bool = sqlx::query_scalar(
        "SELECT id_document_unreadable FROM lead_gwg_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert!(!unreadable);
    // Staff see one current scan, the new one.
    let (status, intake) = request(
        &app,
        "GET",
        &format!("/leads/{lead_id}/portal-intake"),
        &app.pm(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    let staff_copies = intake["identity_documents"].as_array().unwrap();
    assert_eq!(staff_copies.len(), 1, "{intake}");
    assert_eq!(staff_copies[0]["id"], second);
    assert_eq!(staff_copies[0]["reviewed"], false);

    // Staff accept the new scan (valid data): a further copy never replaces it.
    let (status, data) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/identity-document-data"),
        &app.pm(),
        Some(json!({ "id_document_type": "passport", "id_document_number": "AB123456", "id_valid_until": "2099-01-31" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    let (status, body) = upload(&app, &format!("{path}/identity-document"), &patient).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["follow_up"]["refused_identity_documents"], json!([]));
    assert_eq!(body["identity_documents"].as_array().unwrap().len(), 2);
    let (withdrawn, _, _, audit) = replaced_copy(&app, &second).await;
    assert!(!withdrawn && audit.is_null());

    // A representative's scan: the same rule, with the person named.
    let agent = Uuid::new_v4();
    let agent_path = format!("{path}/representatives/{agent}");
    let (status, body) = request(
        &app,
        "POST",
        &format!("{path}/representation"),
        &patient,
        Some(json!({ "has_representative": true, "under_guardianship": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = request(
        &app,
        "POST",
        &agent_path,
        &patient,
        Some(json!({ "role": "authorised_representative", "last_name": "Muster" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = upload(&app, &format!("{agent_path}/identity-document"), &patient).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let agent_copy: Uuid = sqlx::query_scalar(
        "SELECT document_id FROM lead_portal_uploads WHERE lead_id = $1 AND representative_id = $2",
    )
    .bind(lead_id)
    .bind(agent)
    .fetch_one(app.pool())
    .await
    .unwrap();
    let (status, data) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/representatives/{agent}/identity-document-data"),
        &app.pm(),
        Some(json!({ "id_document_unreadable": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    let (_, before) = request(&app, "GET", &path, &patient, None).await;
    assert_eq!(
        before["follow_up"]["refused_identity_documents"],
        json!([{
            "document_id": agent_copy,
            "file_name": "pass.pdf",
            "reason": "unreadable",
            "representative_id": agent,
        }]),
        "{before}"
    );
    let (status, after) = upload(&app, &format!("{agent_path}/identity-document"), &patient).await;
    assert_eq!(status, StatusCode::CREATED, "{after}");
    assert_eq!(after["follow_up"]["refused_identity_documents"], json!([]));
    let (withdrawn, status, _, audit) = replaced_copy(&app, &json!(agent_copy)).await;
    assert!(withdrawn);
    assert_eq!(status, "archived");
    assert_eq!(audit["kind"], "representative_identity", "{audit}");
    assert_eq!(audit["representative_id"], json!(agent), "{audit}");
    let current: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM lead_portal_uploads WHERE lead_id = $1 AND representative_id = $2 AND withdrawn_at IS NULL",
    )
    .bind(lead_id)
    .bind(agent)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(current, 1);
    let unreadable: bool = sqlx::query_scalar(
        "SELECT id_document_unreadable FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2",
    )
    .bind(lead_id)
    .bind(agent)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert!(!unreadable);
    // The lead's own accepted copies stay untouched by the person's scan.
    assert_eq!(after["identity_documents"].as_array().unwrap().len(), 2);
}

/// The lead "sends": the request's submit, stamped after every change the
/// cabinet made (the server's own send runs on the same monotonic clock).
async fn send_request(app: &TestApp, lead_id: Uuid) {
    sqlx::query(
        "UPDATE leads SET portal_submitted_at = GREATEST(
             clock_timestamp(),
             (SELECT max((f.value->>'at')::timestamptz)
              FROM jsonb_each(portal_field_updates) f
              WHERE f.value ? 'at'))
         WHERE id = $1",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
}

/// A lead with a cabinet login, a German citizen; its patient bearer.
async fn cabinet_lead(app: &TestApp, first_name: &str) -> (Uuid, String) {
    let (status, created) = request(
        app,
        "POST",
        "/leads",
        &app.pm(),
        Some(json!({
            "first_name": first_name,
            "last_name": "Muster",
            "email": format!("{}-{}@example.com", first_name.to_lowercase(), Uuid::new_v4().simple()),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let user_id: Uuid = created["portal_account"]["user_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    sqlx::query("UPDATE leads SET citizenships = '{DE}', country = 'DE' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    (lead_id, app.bearer(user_id, "patient"))
}

async fn answer(app: &TestApp, lead_id: Uuid, patient: &str, body: Value) {
    let (status, saved) = request(
        app,
        "POST",
        &format!("/me/lead-requests/{lead_id}/identification"),
        patient,
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
}

/// Owner decision 2026-10-25 «Рахувати лише відправлене» (DEV QA F-F1, lead
/// 7a7550cb…: a sanctions «Ja» autosaved for seconds and corrected to «Nein»
/// before the send kept T15 and level 3): the lead's own answers fire only
/// once sent; an unsent answer fires nothing and leaves nothing; a sent
/// «Ja» stays sticky; staff's entries fire at once.
#[tokio::test]
async fn only_sent_cabinet_answers_fire_triggers() {
    let Some(app) = test_app().await else { return };
    let (lead_id, patient) = cabinet_lead(&app, "Sina").await;
    let (status, started) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    assert_eq!(started["level"], 1, "{started}");

    // Autosaved «Ja», not sent: no trigger.
    answer(&app, lead_id, &patient, json!({ "sanctions_links": true })).await;
    let staff = assessment(&app, lead_id).await;
    assert!(trigger(&staff, "T15", "patient").is_none(), "{staff}");
    assert_eq!(staff["level"], 1, "{staff}");
    // Corrected to «Nein» and sent: nothing remains.
    answer(&app, lead_id, &patient, json!({ "sanctions_links": false })).await;
    send_request(&app, lead_id).await;
    let staff = assessment(&app, lead_id).await;
    assert!(trigger(&staff, "T15", "patient").is_none(), "{staff}");
    assert_eq!(staff["level"], 1, "{staff}");

    // A «Ja» counts once sent and stays sticky.
    answer(&app, lead_id, &patient, json!({ "sanctions_links": true })).await;
    assert!(trigger(&assessment(&app, lead_id).await, "T15", "patient").is_none());
    send_request(&app, lead_id).await;
    let staff = assessment(&app, lead_id).await;
    let t15 = trigger(&staff, "T15", "patient")
        .cloned()
        .unwrap_or_else(|| panic!("a sent «Ja» fires T15: {staff}"));
    assert_eq!(t15["active"], true, "{staff}");
    assert_eq!(staff["level"], 3, "{staff}");
    // Changed to «Nein», not sent: T15 stays exactly as sent.
    answer(&app, lead_id, &patient, json!({ "sanctions_links": false })).await;
    let staff = assessment(&app, lead_id).await;
    let unsent = trigger(&staff, "T15", "patient").cloned().unwrap();
    assert_eq!(unsent["active"], true, "{staff}");
    assert!(unsent["inactive_since"].is_null(), "{staff}");
    // Sent: the trigger stays (sticky), marked inactive since then.
    send_request(&app, lead_id).await;
    let staff = assessment(&app, lead_id).await;
    let sent = trigger(&staff, "T15", "patient")
        .cloned()
        .unwrap_or_else(|| panic!("a sent «Ja» stays: {staff}"));
    assert_eq!(sent["active"], false, "{staff}");
    assert!(sent["inactive_since"].is_string(), "{staff}");
    assert_eq!(staff["level"], 3, "{staff}");

    // Staff's own data count at once, also while the lead has an unsent
    // answer: a PEP «Ja» waits, the citizenship staff entered fires T1.
    answer(&app, lead_id, &patient, json!({ "pep_self": true })).await;
    sqlx::query("UPDATE leads SET citizenships = '{IR}' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let staff = assessment(&app, lead_id).await;
    assert!(trigger(&staff, "T1", "patient").is_some(), "{staff}");
    assert!(trigger(&staff, "T14", "patient").is_none(), "{staff}");
    // The follow-up's send counts as well.
    sqlx::query(
        "UPDATE lead_risk_assessments
         SET follow_up_answered_at = clock_timestamp() + interval '1 second'
         WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    let staff = assessment(&app, lead_id).await;
    assert!(trigger(&staff, "T14", "patient").is_some(), "{staff}");
}

/// Owner 2026-11-30 (QA C-1): staff filling in the client's form while the
/// follow-up asks wait for «Отправить за клиента» like the client — a saved
/// PEP or sanctions «Да» fires nothing until sent, the send fires it; also
/// after the follow-up was answered once (the change must be sendable).
#[tokio::test]
async fn staff_answers_in_the_client_form_count_once_sent_for_the_client() {
    let Some(app) = test_app().await else { return };
    let (lead_id, patient) = cabinet_lead(&app, "Reza").await;
    let path = format!("/me/lead-requests/{lead_id}");
    let (status, started) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let (status, body) = request(
        &app,
        "POST",
        &format!("{path}/payer"),
        &patient,
        Some(json!({ "payer_kind": "self", "acts_on_own_account": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = request(
        &app,
        "POST",
        &format!("{path}/consent"),
        &patient,
        Some(json!({ "purpose": "lead_inquiry_processing", "version": CONSENT_VERSION, "language": "de" })),
    )
    .await;
    assert!(status.is_success());
    send_request(&app, lead_id).await;
    let (status, body) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "request_more", "reason": "Please answer the legal questions", "blocks": ["L"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let staff_answer = |body: Value| {
        let app = &app;
        async move {
            let (status, saved) = request(
                app,
                "POST",
                &format!("/me/lead-requests/{lead_id}/identification"),
                &app.pm(),
                Some(body),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{saved}");
        }
    };
    // Saved by staff, not sent: nothing fires, the status still waits.
    staff_answer(json!({
        "pep_self": true, "pep_related": false, "sanctions_links": true,
        "pep_office": "Bürgermeister", "pep_country": "UA", "pep_period": "2010 bis 2014",
        "pep_wealth_origin": "Gehalt", "sanctions_link_name": "Synthetic Trading",
        "sanctions_link_kind": "business", "sanctions_link_since_extent": "seit 2019, gering",
    }))
    .await;
    let staff = assessment(&app, lead_id).await;
    assert!(trigger(&staff, "T14", "patient").is_none(), "{staff}");
    assert!(trigger(&staff, "T15", "patient").is_none(), "{staff}");
    assert_eq!(staff["level"], 1, "{staff}");
    assert_eq!(staff["status"], "awaiting_answers", "{staff}");
    // Like a client's unsent answer it holds the Patientenformular.
    let changed = || {
        let app = &app;
        async move {
            let (status, intake) = request(
                app,
                "GET",
                &format!("/leads/{lead_id}/portal-intake"),
                &app.ceo(),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{intake}");
            intake["changed_since_submit"].clone()
        }
    };
    assert_eq!(changed().await, json!(true));

    // The cabinet asks what the «Да» brings (level 3 opens A, I, K), so the
    // send is recorded here as `follow-up/submit` records it: both fire, K.o.
    follow_up_sent(&app, lead_id).await;
    let staff = assessment(&app, lead_id).await;
    assert!(trigger(&staff, "T14", "patient").is_some(), "{staff}");
    assert!(trigger(&staff, "T15", "patient").is_some(), "{staff}");
    assert_eq!(staff["level"], 3, "{staff}");
    assert_eq!(changed().await, json!(false));

    // Answered once, then a staff change while L stays requested: it waits,
    // the cabinet offers the send again, and the send counts.
    let (lead_id, patient) = cabinet_lead(&app, "Nima").await;
    let path = format!("/me/lead-requests/{lead_id}");
    let (status, started) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    for (endpoint, body) in [
        (
            "payer",
            json!({ "payer_kind": "self", "acts_on_own_account": true }),
        ),
        (
            "consent",
            json!({ "purpose": "lead_inquiry_processing", "version": CONSENT_VERSION, "language": "de" }),
        ),
    ] {
        let (status, saved) = request(
            &app,
            "POST",
            &format!("{path}/{endpoint}"),
            &patient,
            Some(body),
        )
        .await;
        assert!(status.is_success(), "{saved}");
    }
    // A copy of the passport, so block I (T12) asks nothing.
    let (status, body) = upload(&app, &format!("{path}/identity-document"), &patient).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    send_request(&app, lead_id).await;
    let (status, body) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "request_more", "reason": "Please answer the legal questions", "blocks": ["L"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let answer_as_staff = |body: Value| {
        let app = &app;
        async move {
            let (status, saved) = request(
                app,
                "POST",
                &format!("/me/lead-requests/{lead_id}/identification"),
                &app.pm(),
                Some(body),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{saved}");
        }
    };
    let send_again = || {
        let app = &app;
        async move {
            request(
                app,
                "POST",
                &format!("/me/lead-requests/{lead_id}/follow-up/submit"),
                &app.pm(),
                Some(json!({ "recorded_how": "in_person" })),
            )
            .await
        }
    };
    answer_as_staff(json!({ "pep_self": false, "pep_related": false, "sanctions_links": false }))
        .await;
    let (status, sent) = send_again().await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert!(sent["follow_up"]["answered_at"].is_string(), "{sent}");
    // The risk block says staff sent it for the client (QA 2026-11-30, S3).
    let staff = assessment(&app, lead_id).await;
    assert_eq!(staff["follow_up_answered_by_staff"], true, "{staff}");
    let answered = staff["history"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|event| event["kind"] == "follow_up_answered")
        .cloned()
        .unwrap_or_default();
    assert_eq!(answered["actor_staff"], true, "{answered}");
    answer_as_staff(json!({
        "pep_self": true, "pep_office": "Abgeordneter", "pep_country": "UA",
        "pep_period": "2018 bis 2022", "pep_wealth_origin": "Gehalt",
    }))
    .await;
    let staff = assessment(&app, lead_id).await;
    assert!(trigger(&staff, "T14", "patient").is_none(), "{staff}");
    assert_eq!(staff["level"], 1, "{staff}");
    // The change is sendable: an unchanged repeat would record nothing.
    let (status, form) = request(&app, "GET", &path, &app.pm(), None).await;
    assert_eq!(status, StatusCode::OK, "{form}");
    assert_eq!(form["follow_up"]["changed_since_answer"], true, "{form}");
    follow_up_sent(&app, lead_id).await;
    let staff = assessment(&app, lead_id).await;
    assert!(trigger(&staff, "T14", "patient").is_some(), "{staff}");
    assert_eq!(staff["level"], 3, "{staff}");
}

/// The follow-up's send as `follow-up/submit` stores it, after every save.
async fn follow_up_sent(app: &TestApp, lead_id: Uuid) {
    sqlx::query(
        "UPDATE lead_risk_assessments
         SET follow_up_answered_at = clock_timestamp() + interval '1 second'
         WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
}

/// Owner 2026-11-30 (QA A-17): an answer the client saved after the last
/// send and never sent stands once the follow-up is closed; staff see the
/// part of the form marked (`unsent_changes`), also after the release. Staff's
/// own entries, earlier saves and a send — also one a later "request more"
/// cleared — leave no mark.
#[tokio::test]
async fn staff_see_which_answers_the_client_saved_but_did_not_send() {
    let Some(app) = test_app().await else { return };
    let (lead_id, patient) = cabinet_lead(&app, "Amir").await;
    let (status, started) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    sqlx::query(
        r#"UPDATE leads SET portal_submitted_at = clock_timestamp() - interval '1 hour',
                  portal_field_updates = jsonb_build_object(
                      'statements', jsonb_build_object(
                          'at', clock_timestamp() - interval '2 hours', 'kind', 'self'),
                      'enhanced_details', jsonb_build_object(
                          'at', clock_timestamp() - interval '10 minutes', 'kind', 'self'),
                      'representation', jsonb_build_object(
                          'at', clock_timestamp() - interval '10 minutes', 'kind', 'staff'))
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    let unsent = || {
        let app = &app;
        async move {
            let (status, intake) = request(
                app,
                "GET",
                &format!("/leads/{lead_id}/portal-intake"),
                &app.ceo(),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{intake}");
            intake["unsent_changes"].clone()
        }
    };
    assert_eq!(unsent().await, json!(["enhanced_details"]));
    // Released: the follow-up is closed, the answer stands — still marked.
    sqlx::query("UPDATE lead_risk_assessments SET status = 'released' WHERE lead_id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    assert_eq!(unsent().await, json!(["enhanced_details"]));
    // A follow-up send after it, recorded in the history although a later
    // "request more" cleared `follow_up_answered_at`: nothing is unsent.
    sqlx::query(
        r#"INSERT INTO lead_risk_events (lead_id, at, kind, level, triggers, status, cause)
           VALUES ($1, clock_timestamp() - interval '5 minutes', 'follow_up_answered', 1, '[]',
                   'clear', 'cabinet')"#,
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    assert_eq!(unsent().await, json!([]));

    // The QA case through the cabinet: block A is asked again, the client
    // changes the profession (a marker with the value's digest) and does not
    // send it.
    sqlx::query(
        "UPDATE lead_risk_assessments SET status = 'awaiting_answers', requested_blocks = ARRAY['A'],
                follow_up_answered_at = NULL
         WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    let path = format!("/me/lead-requests/{lead_id}");
    let (status, _) = request(
        &app,
        "POST",
        &format!("{path}/consent"),
        &patient,
        Some(json!({ "purpose": "lead_inquiry_processing", "version": CONSENT_VERSION, "language": "de" })),
    )
    .await;
    assert!(status.is_success());
    let (status, saved) = request(
        &app,
        "POST",
        &format!("{path}/enhanced-details"),
        &patient,
        Some(json!({ "occupation": "QA Senior Engineer" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(unsent().await, json!(["enhanced_details"]));
    // Field by field (owner 2026-11-30, A-17): the mark goes next to the
    // profession, and next to the sector once that changes too.
    let unsent_fields = || {
        let app = &app;
        async move {
            let (status, intake) = request(
                app,
                "GET",
                &format!("/leads/{lead_id}/portal-intake"),
                &app.ceo(),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{intake}");
            intake["unsent_fields"].clone()
        }
    };
    assert_eq!(
        unsent_fields().await,
        json!({ "enhanced_details": ["occupation"] })
    );
    let (status, saved) = request(
        &app,
        "POST",
        &format!("{path}/enhanced-details"),
        &patient,
        Some(json!({ "sector": "Maschinenbau" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        unsent_fields().await,
        json!({ "enhanced_details": ["occupation", "sector"] })
    );
    // Sent with the follow-up: no field is marked any more.
    sqlx::query(
        "UPDATE lead_risk_assessments SET follow_up_answered_at = clock_timestamp() WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    assert_eq!(unsent_fields().await, json!({}));
}

/// No tipping-off (QA 2026-10-30): a held lead's own login gets the same
/// refusal as any other client from the staff routes, never the gate's reason.
#[tokio::test]
async fn a_client_login_never_learns_of_a_hold_from_the_gate() {
    let Some(app) = test_app().await else { return };
    let (lead_id, patient) = cabinet_lead(&app, "Tari").await;
    sqlx::query("UPDATE leads SET citizenships = '{IR}' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let held_for_staff = qualify(&app, lead_id).await;
    assert!(held(&held_for_staff), "{}", held_for_staff.1);
    for path in ["qualify", "convert"] {
        let (status, body) = request(
            &app,
            "POST",
            &format!("/leads/{lead_id}/{path}"),
            &patient,
            Some(json!({ "status": "qualified" })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert!(!body.to_string().contains("risk"), "{body}");
        assert!(!body.to_string().contains("sanction"), "{body}");
    }
}

/// The cabinet's own payment route (section 8, the billing marker) follows
/// the same rule (owner decision 2026-10-26): an unsent «cash» fires no T9,
/// the send does.
#[tokio::test]
async fn the_cabinets_payment_route_counts_once_sent() {
    let Some(app) = test_app().await else { return };
    let (lead_id, patient) = cabinet_lead(&app, "Rita").await;
    let (status, started) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let (status, body) = request(
        &app,
        "POST",
        &format!("/me/lead-requests/{lead_id}/payer"),
        &patient,
        Some(json!({ "payer_kind": "self", "acts_on_own_account": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    send_request(&app, lead_id).await;
    let (status, body) = request(
        &app,
        "POST",
        &format!("/me/lead-requests/{lead_id}/billing"),
        &patient,
        Some(json!({ "payment_method": "cash" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let staff = assessment(&app, lead_id).await;
    assert!(trigger(&staff, "T9", "patient").is_none(), "{staff}");
    send_request(&app, lead_id).await;
    let staff = assessment(&app, lead_id).await;
    let t9 = trigger(&staff, "T9", "patient")
        .cloned()
        .unwrap_or_else(|| panic!("a sent «cash» fires T9: {staff}"));
    assert_eq!(t9["active"], true, "{staff}");
}

/// Before the rule (owner decision 2026-10-25), an autosaved «Ja» corrected
/// before the send left a sticky T15 (DEV lead 7a7550cb…). The history shows
/// it was never sent: the next evaluation withdraws it. A «Ja» that was sent
/// stays.
#[tokio::test]
async fn a_trigger_only_an_unsent_answer_left_is_withdrawn() {
    let Some(app) = test_app().await else { return };
    for (sent_in_between, name) in [(false, "Leni"), (true, "Mara")] {
        let lead_id = insert_lead(&app, name, &["DE"]).await;
        sqlx::query(
            "INSERT INTO lead_gwg_declarations (lead_id, sanctions_links) VALUES ($1, false)",
        )
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
        let (status, started) = request(
            &app,
            "POST",
            &format!("/leads/{lead_id}/risk-assessment/restart"),
            &app.ceo(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{started}");
        // As stored by the old server: submit at t0, an autosaved «Ja» at t1
        // raised T15, «Nein» at t2 made it inactive, the follow-up was sent
        // after it. With `sent_in_between` the «Ja» was sent at t0 = t1 + 10 s.
        let t1 = chrono::Utc::now() - chrono::Duration::minutes(10);
        let t2 = t1 + chrono::Duration::seconds(20);
        let submitted = if sent_in_between {
            t1 + chrono::Duration::seconds(10)
        } else {
            t1 - chrono::Duration::seconds(30)
        };
        sqlx::query("UPDATE leads SET portal_submitted_at = $2 WHERE id = $1")
            .bind(lead_id)
            .bind(submitted)
            .execute(app.pool())
            .await
            .unwrap();
        let t15 = json!([{
            "key": "T15", "subject": "patient", "variant": null, "points": 0,
            "knockout": true, "first_fired_at": t1, "last_fired_at": t1,
            "active": false, "inactive_since": t2,
        }]);
        sqlx::query(
            "UPDATE lead_risk_assessments SET triggers = $2, level = 3, knockout = true,
                    follow_up_answered_at = $3
             WHERE lead_id = $1",
        )
        .bind(lead_id)
        .bind(&t15)
        .bind(t2 + chrono::Duration::seconds(5))
        .execute(app.pool())
        .await
        .unwrap();
        sqlx::query(
            r#"INSERT INTO lead_risk_events (lead_id, at, kind, level, triggers, status, cause)
               VALUES ($1, $2, 'raised', 3, '[{"key": "T15", "subject": "patient"}]',
                       'awaiting_answers', 'cabinet')"#,
        )
        .bind(lead_id)
        .bind(t1 - chrono::Duration::milliseconds(5))
        .execute(app.pool())
        .await
        .unwrap();
        let staff = assessment(&app, lead_id).await;
        if sent_in_between {
            assert!(trigger(&staff, "T15", "patient").is_some(), "{staff}");
            assert_eq!(staff["level"], 3, "{staff}");
        } else {
            assert!(trigger(&staff, "T15", "patient").is_none(), "{staff}");
            assert_eq!(staff["level"], 1, "{staff}");
        }
    }
}

/// DEV QA 2026-10-25, F-F9: the review queue listed a converted lead as
/// "waiting for answers". A converted, archived or deleted lead leaves it.
#[tokio::test]
async fn the_review_queue_lists_open_leads_only() {
    let Some(app) = test_app().await else { return };
    let mut leads = Vec::new();
    for (name, closed) in [
        ("Queue", None),
        ("Converted", Some("converted")),
        ("Archived", Some("archived")),
        ("Deleted", Some("deleted")),
    ] {
        let lead_id = insert_lead(&app, name, &["IR"]).await;
        let (status, started) = request(
            &app,
            "POST",
            &format!("/leads/{lead_id}/risk-assessment/restart"),
            &app.ceo(),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{started}");
        leads.push((lead_id, closed));
    }
    let queued = |queue: &Value, lead_id: Uuid| {
        queue["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["lead_id"] == json!(lead_id))
    };
    let (status, queue) = request(&app, "GET", "/compliance/risk-reviews", &app.ceo(), None).await;
    assert_eq!(status, StatusCode::OK, "{queue}");
    for (lead_id, _) in &leads {
        assert!(queued(&queue, *lead_id), "{queue}");
    }
    for (lead_id, closed) in &leads {
        if let Some(closed) = closed {
            sqlx::query("UPDATE leads SET qualification_status = $2 WHERE id = $1")
                .bind(lead_id)
                .bind(closed)
                .execute(app.pool())
                .await
                .unwrap();
        }
    }
    let (status, queue) = request(&app, "GET", "/compliance/risk-reviews", &app.ceo(), None).await;
    assert_eq!(status, StatusCode::OK, "{queue}");
    for (lead_id, closed) in &leads {
        assert_eq!(queued(&queue, *lead_id), closed.is_none(), "{queue}");
    }
}

/// A minor lead (synthetic) with its trusted contacts.
async fn insert_minor_lead(app: &TestApp, first_name: &str, contacts: Value) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, date_of_birth, citizenships, country,
                              email, created_by, trusted_contacts)
           VALUES ($1, 'Kindtest', '2016-03-05', '{DE}', 'DE', $2, $3, $4)
           RETURNING id"#,
    )
    .bind(first_name)
    .bind(format!("lead-{}@example.com", Uuid::new_v4().simple()))
    .bind(app.pm_id)
    .bind(contacts)
    .fetch_one(app.pool())
    .await
    .unwrap()
}

fn minor_contact(name: &str, relation: &str) -> Value {
    json!({
        "id": Uuid::new_v4(),
        "name": name,
        "relation": relation,
        "email": format!("contact-{}@example.com", Uuid::new_v4().simple()),
        "birth_date": "1985-03-02"
    })
}

/// Owner 2026-11-02 (DEV): a minor represented by the mother and the father
/// got T13 «Minderjährig, vertreten oder unter Betreuung». T13 now fires only
/// for a representation by others than the parents or a guardianship; the
/// T13 the parents set under the old rule is withdrawn at the next
/// evaluation (opening the assessment), with its history event.
#[tokio::test]
async fn t13_fires_for_a_guardian_not_for_the_parents_of_a_minor() {
    let Some(app) = test_app().await else { return };
    let lead_id = insert_minor_lead(
        &app,
        "Lotte",
        json!([
            minor_contact("Olga Kindtest", "mother"),
            minor_contact("Otto Kindtest", "father")
        ]),
    )
    .await;
    sqlx::query("INSERT INTO lead_gwg_declarations (lead_id, custody) VALUES ($1, 'joint')")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let preview = assessment(&app, lead_id).await;
    assert!(
        !preview["preview"].to_string().contains("\"T13\""),
        "{preview}"
    );
    let (status, started) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let started = assessment(&app, lead_id).await;
    assert!(trigger(&started, "T13", "patient").is_none(), "{started}");

    // As stored under the old rule: T13 of the patient, 1 point.
    let t0 = chrono::Utc::now() - chrono::Duration::minutes(10);
    let mut stored: Vec<Value> = sqlx::query_scalar::<_, Value>(
        "SELECT triggers FROM lead_risk_assessments WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap()
    .as_array()
    .cloned()
    .unwrap_or_default();
    stored.push(json!({
        "key": "T13", "subject": "patient", "variant": null, "points": 1,
        "knockout": false, "first_fired_at": t0, "last_fired_at": t0, "active": true,
    }));
    sqlx::query("UPDATE lead_risk_assessments SET triggers = $2 WHERE lead_id = $1")
        .bind(lead_id)
        .bind(Value::Array(stored))
        .execute(app.pool())
        .await
        .unwrap();
    let after = assessment(&app, lead_id).await;
    assert!(trigger(&after, "T13", "patient").is_none(), "{after}");
    assert_eq!(after["points"], started["points"], "{after}");
    let withdrawn = after["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["kind"] == "trigger_withdrawn")
        .count();
    assert_eq!(withdrawn, 1, "{after}");

    // The custody passes to a guardian (Vormund) on file: T13 fires.
    sqlx::query("UPDATE lead_gwg_declarations SET custody = 'guardian' WHERE lead_id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    sqlx::query("UPDATE leads SET trusted_contacts = trusted_contacts || $2::jsonb WHERE id = $1")
        .bind(lead_id)
        .bind(json!([minor_contact("Vera Vormund", "guardian")]))
        .execute(app.pool())
        .await
        .unwrap();
    let guardian = assessment(&app, lead_id).await;
    let t13 = trigger(&guardian, "T13", "patient").expect("T13 for the guardian");
    assert_eq!(t13["points"], 1, "{guardian}");

    // An adult with an authorised representative: T13 (the live preview).
    let adult = insert_lead(&app, "Bruno", &["DE"]).await;
    sqlx::query(
        "INSERT INTO lead_gwg_declarations (lead_id, has_representative, under_guardianship)
         VALUES ($1, true, false)",
    )
    .bind(adult)
    .execute(app.pool())
    .await
    .unwrap();
    let preview = assessment(&app, adult).await;
    assert!(
        preview["preview"].to_string().contains("\"T13\""),
        "{preview}"
    );
}

/// Owner 2026-11-02: a minor's parent without a billing role is screened
/// against the sanctions lists only; its countries raise no risk trigger
/// until it receives the invoices or pays.
#[tokio::test]
async fn a_parent_without_a_billing_role_raises_no_country_trigger() {
    let Some(app) = test_app().await else {
        return;
    };
    let parent_id = Uuid::new_v4();
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, date_of_birth, citizenships, country,
                              email, created_by, trusted_contacts)
           VALUES ('Lena', 'Ohnerolle', '2016-03-05', '{DE}', 'DE', $1, $2, $3)
           RETURNING id"#,
    )
    .bind(format!("lead-{}@example.com", Uuid::new_v4().simple()))
    .bind(app.pm_id)
    .bind(json!([{
        "id": parent_id,
        "name": "Olga Ohnerolle",
        "relation": "mother",
        "email": format!("parent-{}@example.com", Uuid::new_v4().simple()),
        "birth_date": "1988-02-02",
        "citizenships": ["IR"]
    }]))
    .fetch_one(app.pool())
    .await
    .unwrap();
    // Before the request is sent the live evaluation is the preview.
    let without_role = assessment(&app, lead_id).await["preview"].clone();
    assert!(
        trigger(&without_role, "T1", "representative").is_none(),
        "{without_role}"
    );

    // The mother receives the invoices: her citizenship counts.
    let (status, body) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/representatives/{parent_id}/billing-role"),
        &app.pm(),
        Some(json!({ "receives_invoice": true, "pays": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let with_role = assessment(&app, lead_id).await["preview"].clone();
    assert!(
        trigger(&with_role, "T1", "representative").is_some(),
        "{with_role}"
    );
}

/// QA 2026-11-30, B-4: a minor at level 2 whose father pays showed block A
/// «Источник средств» as answered while nobody stated the father's funds.
/// Staff see the payer's funds missing until the father's questionnaire or
/// staff's own entry states them; the cabinet's follow-up does not wait for
/// them (the mother cannot answer them).
#[tokio::test]
async fn block_a_waits_for_the_paying_parents_funds() {
    let Some(app) = test_app().await else { return };
    let father = minor_contact("Felix Kindtest", "father");
    let father_id: Uuid = father["id"].as_str().unwrap().parse().unwrap();
    let lead_id = insert_minor_lead(
        &app,
        "Noah",
        json!([minor_contact("Olga Kindtest", "mother"), father]),
    )
    .await;
    sqlx::query("UPDATE leads SET citizenships = '{IR}' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO lead_gwg_declarations (lead_id, custody) VALUES ($1, 'joint')")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let (status, body) = request(
        &app,
        "PUT",
        &format!("/leads/{lead_id}/representatives/{father_id}/billing-role"),
        &app.pm(),
        Some(json!({ "receives_invoice": true, "pays": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, started) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let staff = assessment(&app, lead_id).await;
    assert_eq!(staff["level"], 2, "{staff}");
    let block = &staff["blocks"]["A"];
    assert_eq!(block["open"], true, "{staff}");
    assert_eq!(block["answered"], false, "{staff}");
    assert!(
        block["missing"]
            .as_array()
            .unwrap()
            .contains(&json!("payer_funds_source")),
        "{staff}"
    );

    // Staff state the father's funds on the declaration: answered.
    sqlx::query(
        "UPDATE lead_payer_declarations SET source_of_funds = 'savings' WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    let staff = assessment(&app, lead_id).await;
    assert!(
        !staff["blocks"]["A"]["missing"]
            .as_array()
            .unwrap()
            .contains(&json!("payer_funds_source")),
        "{staff}"
    );
}

#[tokio::test]
async fn a_converted_leads_assessment_is_frozen() {
    let Some(app) = test_app().await else { return };
    let lead_id = insert_lead(&app, "Frieda", &["IR"]).await;
    assert!(held(&qualify(&app, lead_id).await));
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, 'Frieda', 'Muster', '1980-01-01', 'diverse', $2) RETURNING id"#,
    )
    .bind(format!(
        "P-RISK-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    ))
    .bind(app.ceo_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    sqlx::query("UPDATE leads SET converted_patient_id = $2 WHERE id = $1")
        .bind(lead_id)
        .bind(patient_id)
        .execute(app.pool())
        .await
        .unwrap();

    // Neither a restart nor a decision changes the frozen lead (QA 2026-11-10).
    let (status, body) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "lead_converted", "{body}");
    let (status, body) = decide(
        &app,
        &app.ceo(),
        lead_id,
        json!({ "decision": "release", "reason": "Identity verified in person" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "lead_converted", "{body}");
    // Reading it still works.
    assert_eq!(assessment(&app, lead_id).await["level"], 2);
}

/// Owner 2026-11-10: the parent without a billing role whose country is on a
/// list is shown in the assessment, and Sales (or the CEO) confirms being
/// aware; the confirmation is stored with who gave it and audited.
#[tokio::test]
async fn sales_acknowledge_a_listed_parent_without_a_billing_role() {
    let Some(app) = test_app().await else {
        return;
    };
    let parent_id = Uuid::new_v4();
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, date_of_birth, citizenships, country,
                              email, created_by, trusted_contacts)
           VALUES ('Mila', 'Kenntnis', '2015-04-06', '{DE}', 'DE', $1, $2, $3)
           RETURNING id"#,
    )
    .bind(format!("lead-{}@example.com", Uuid::new_v4().simple()))
    .bind(app.pm_id)
    .bind(json!([{
        "id": parent_id,
        "name": "Reza Kenntnis",
        "relation": "father",
        "email": format!("parent-{}@example.com", Uuid::new_v4().simple()),
        "birth_date": "1985-01-01",
        "citizenships": ["IR"]
    }]))
    .fetch_one(app.pool())
    .await
    .unwrap();

    let read = assessment(&app, lead_id).await;
    let parents = read["uncounted_parents"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(parents.len(), 1, "{read}");
    assert_eq!(parents[0]["representative_id"], parent_id.to_string());
    assert_eq!(parents[0]["countries"], json!(["IR"]), "{read}");
    assert!(parents[0]["acknowledged_at"].is_null(), "{read}");

    // QA 2026-11-10, C-F4: until then the release list holds the conversion
    // (and only the conversion) with a reason of its own.
    let unacknowledged =
        "A parent who is not counted waits for the acknowledgement of the CEO or Sales";
    let reasons_of = |lead: &Value, list: &str| -> Vec<String> {
        lead["readiness"][list]
            .as_array()
            .map(|reasons| {
                reasons
                    .iter()
                    .filter_map(|reason| reason.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (status, lead) = request(&app, "GET", &format!("/leads/{lead_id}"), &app.ceo(), None).await;
    assert_eq!(status, StatusCode::OK, "{lead}");
    assert!(
        reasons_of(&lead, "blocking_reasons")
            .iter()
            .any(|reason| reason == unacknowledged),
        "{lead}"
    );
    assert!(
        reasons_of(&lead, "qualification_reasons")
            .iter()
            .all(|reason| reason != unacknowledged),
        "{lead}"
    );

    let path =
        format!("/leads/{lead_id}/risk-assessment/uncounted-parents/{parent_id}/acknowledge");
    // Somebody else's id is not a parent of this lead.
    let (status, body) = request(
        &app,
        "POST",
        &format!(
            "/leads/{lead_id}/risk-assessment/uncounted-parents/{}/acknowledge",
            Uuid::new_v4()
        ),
        &app.sales(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    let (status, body) = request(&app, "POST", &path, &app.sales(), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let parent = &body["uncounted_parents"][0];
    assert!(parent["acknowledged_at"].is_string(), "{body}");
    assert!(parent["acknowledged_by_name"].is_string(), "{body}");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'lead_uncounted_parent_acknowledged' AND entity_id = $1",
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(audited, 1);
    // Acknowledged: the release list no longer names the parent.
    let (status, lead) = request(&app, "GET", &format!("/leads/{lead_id}"), &app.ceo(), None).await;
    assert_eq!(status, StatusCode::OK, "{lead}");
    assert!(
        reasons_of(&lead, "blocking_reasons")
            .iter()
            .all(|reason| reason != unacknowledged),
        "{lead}"
    );
}
