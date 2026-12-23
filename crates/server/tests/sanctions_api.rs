use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";
const SYNTHETIC_LIST: &str = include_str!("../src/sanctions/testdata/synthetic_fsf_1_1.xml");
const SYNTHETIC_BANK_LIST: &str =
    include_str!("../src/sanctions/testdata/synthetic_fsf_1_1_banks.xml");

struct TestApp {
    suite: support::TestSuiteContext,
    ceo_id: Uuid,
    pm_id: Uuid,
    sales_id: Uuid,
    it_admin_id: Uuid,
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
    fn it_admin(&self) -> String {
        self.bearer(self.it_admin_id, "it_admin")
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
        "sanctions-{role}-{}@example.com",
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
    let it_admin_id = seed_user(&suite.pool, "it_admin", "Ivo Admin").await;
    Some(TestApp {
        suite,
        ceo_id,
        pm_id,
        sales_id,
        it_admin_id,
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

async fn upload_list(app: &TestApp, bearer: &str, xml: &str) -> (StatusCode, Value) {
    let boundary = format!("----gmed-sanctions-{}", Uuid::new_v4().simple());
    let body = format!(
        "--{boundary}\r\n\
Content-Disposition: form-data; name=\"file\"; filename=\"FULL-1_1.xml\"\r\n\
Content-Type: application/xml\r\n\r\n\
{xml}\r\n\
--{boundary}--\r\n"
    );
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/sanctions/list/upload")
        .header("Authorization", bearer)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = app.suite.app.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn insert_lead(
    app: &TestApp,
    first_name: &str,
    last_name: &str,
    date_of_birth: Option<&str>,
    citizenships: &[&str],
    trusted_contacts: Value,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, date_of_birth, citizenships,
                              trusted_contacts, email, created_by)
           VALUES ($1, $2, $3::date, $4, $5, $6, $7)
           RETURNING id"#,
    )
    .bind(first_name)
    .bind(last_name)
    .bind(date_of_birth)
    .bind(
        citizenships
            .iter()
            .map(|code| code.to_string())
            .collect::<Vec<_>>(),
    )
    .bind(trusted_contacts)
    .bind(format!("lead-{}@example.com", Uuid::new_v4().simple()))
    .bind(app.pm_id)
    .fetch_one(app.pool())
    .await
    .unwrap()
}

async fn lead_status(app: &TestApp, lead_id: Uuid) -> Value {
    let (status, body) = request(
        app,
        "GET",
        &format!("/sanctions/leads/{lead_id}/status"),
        &app.pm(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn enhanced_check(app: &TestApp, lead_id: Uuid) -> Value {
    let (status, body) = request(
        app,
        "GET",
        &format!("/leads/{lead_id}/enhanced-check"),
        &app.pm(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn open_hits(app: &TestApp) -> Vec<Value> {
    let (status, body) = request(app, "GET", "/sanctions/hits?status=open", &app.ceo(), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["hits"].as_array().unwrap().clone()
}

async fn load_synthetic_list(app: &TestApp) {
    let (status, body) = upload_list(app, &app.ceo(), SYNTHETIC_LIST).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["outcome"]["result"], "imported");
    assert_eq!(body["outcome"]["entries"], 3);
    assert_eq!(body["outcome"]["list_date"], "2026-09-30");
}

#[tokio::test]
async fn list_upload_and_live_check() {
    let Some(app) = test_app().await else {
        return;
    };

    let (status, body) = request(
        &app,
        "POST",
        "/sanctions/check",
        &app.sales(),
        Some(json!({ "first_name": "Testomir", "last_name": "Korneev" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "unavailable");

    let (status, _) = upload_list(&app, &app.pm(), SYNTHETIC_LIST).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body) = upload_list(&app, &app.ceo(), "<rss><channel/></rss>").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "list_format");
    load_synthetic_list(&app).await;
    let (status, body) = upload_list(&app, &app.ceo(), SYNTHETIC_LIST).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["outcome"]["result"], "unchanged");

    let (status, body) = request(&app, "GET", "/sanctions/list", &app.ceo(), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["list"]["active"]["entry_count"], 3);
    assert_eq!(body["list"]["active"]["source"], "upload");
    assert_eq!(body["list"]["active"]["imported_by_name"], "Clara Chefin");
    assert_eq!(body["blocked_countries"], json!(["RU"]));
    let (status, _) = request(&app, "GET", "/sanctions/list", &app.pm(), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    for (first, last) in [
        ("Testomir", "Korneev"),
        ("Testomir", "Kornejew"),
        ("Тестомир", "Корнеев"),
    ] {
        let (status, body) = request(
            &app,
            "POST",
            "/sanctions/check",
            &app.sales(),
            Some(json!({ "first_name": first, "last_name": last })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "possible_match", "{first} {last}");
        assert_eq!(body["list_version_date"], "2026-09-30");
        assert_eq!(body.as_object().unwrap().len(), 2, "{body}");
    }
    let (_, body) = request(
        &app,
        "POST",
        "/sanctions/check",
        &app.pm(),
        Some(
            json!({ "first_name": "Anna", "last_name": "Beispiel", "date_of_birth": "1990-01-01" }),
        ),
    )
    .await;
    assert_eq!(body["status"], "clear");
    let (_, body) = request(
        &app,
        "POST",
        "/sanctions/check",
        &app.pm(),
        Some(json!({ "first_name": "Testomir", "last_name": "Korneev", "date_of_birth": "1999-05-05" })),
    )
    .await;
    assert_eq!(body["status"], "clear");

    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'sanctions_list_imported'",
    )
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(audited, 1);
}

#[tokio::test]
async fn the_ceo_checks_any_bank_organisation_or_person_by_hand() {
    let Some(app) = test_app().await else {
        return;
    };
    let ask = async |bearer: String, body: Value| {
        request(&app, "POST", "/sanctions/manual-check", &bearer, Some(body)).await
    };
    let (status, body) = ask(app.ceo(), json!({ "kind": "bank", "name": "Testgrad" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "unavailable", "no list is no clearance");

    let (status, body) = upload_list(&app, &app.ceo(), SYNTHETIC_BANK_LIST).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for (kind, name, expected) in [
        ("bank", "Testgrad Commerce Bank", "possible_match"),
        ("bank", "ПАО Тестградкоммерцбанк", "possible_match"),
        ("bank", "Stadtsparkasse Musterstadt", "clear"),
        ("bank", "Bank AG", "too_general"),
        ("organisation", "Polartek Shipping", "possible_match"),
    ] {
        let (status, body) = ask(app.ceo(), json!({ "kind": kind, "name": name })).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], expected, "{name}: {body}");
        assert_eq!(
            body["matches"].as_array().unwrap().is_empty(),
            expected != "possible_match",
            "{name}: {body}"
        );
    }
    let person = json!({ "kind": "person", "first_name": "Testomir", "name": "Korneev" });
    let (status, body) = ask(app.ceo(), person.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["matches"][0]["entry"]["subject_type"], "person",
        "{body}"
    );

    let (status, _) = ask(app.pm(), person).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = ask(app.ceo(), json!({ "kind": "person", "name": "Korneev" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    assert!(open_hits(&app).await.is_empty(), "a question opens no hit");
    let recorded: Vec<Value> = sqlx::query_scalar(
        "SELECT context FROM audit_log WHERE action = 'sanctions_manual_check' ORDER BY id",
    )
    .fetch_all(app.pool())
    .await
    .unwrap();
    assert_eq!(recorded.len(), 7);
    assert_eq!(recorded[1]["name"], "Testgrad Commerce Bank");
    assert!(recorded[6]["name"].is_null(), "{}", recorded[6]);
}

#[tokio::test]
async fn possible_match_blocks_until_the_ceo_decides_and_confirmation_is_final() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let lead_id = insert_lead(
        &app,
        "Testomir",
        "Korneev",
        Some("1961-11-30"),
        &[],
        json!([]),
    )
    .await;
    let (code, order) = request(
        &app,
        "POST",
        "/orders",
        &app.pm(),
        Some(json!({ "source_lead_id": lead_id })),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{order}");
    let order_id = order["id"].as_str().unwrap().to_string();

    let status = lead_status(&app, lead_id).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    assert_eq!(status["open_hits"], 1);
    assert_eq!(
        status["sanctions_block"]["code"],
        "sanctions_review_pending"
    );
    assert_eq!(status["can_review"], false);
    assert_eq!(
        enhanced_check(&app, lead_id).await,
        json!({ "required": false, "reasons": ["sanctions_review_pending"], "countries": [] })
    );

    let notification: (String, String) = sqlx::query_as(
        "SELECT title, COALESCE(body, '') FROM user_notifications WHERE user_id = $1 AND kind = 'sanctions_possible_match'",
    )
    .bind(app.ceo_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert!(!notification.0.contains("Korneev") && !notification.1.contains("Korneev"));

    let (code, body) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/qualify"),
        &app.pm(),
        Some(json!({ "status": "qualified" })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");
    let (code, body) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/convert"),
        &app.pm(),
        Some(json!({})),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    let (code, body) = request(
        &app,
        "POST",
        "/orders",
        &app.pm(),
        Some(json!({ "source_lead_id": lead_id })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");
    let (code, body) = request(
        &app,
        "POST",
        &format!("/orders/{order_id}/commercial-basis"),
        &app.pm(),
        Some(json!({ "needs_description": "Check-up" })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    let (_, body) = request(
        &app,
        "POST",
        &format!("/orders/{order_id}/status"),
        &app.pm(),
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");
    let (_, body) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/qualify"),
        &app.pm(),
        Some(json!({ "status": "in_progress" })),
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");
    let patient_form = insert_patient_form(&app, lead_id).await;
    for route in ["paper-signature", "mark-signed"] {
        let (code, body) = request(
            &app,
            "POST",
            &format!("/documents/{patient_form}/{route}"),
            &app.pm(),
            Some(json!({ "compliance_kind": "other" })),
        )
        .await;
        assert_eq!(code, StatusCode::CONFLICT, "{route}: {body}");
        assert_eq!(body["error"], "sanctions_review_pending", "{route}");
    }
    assert_consent_and_identity_free(&app, lead_id).await;

    let (code, _) = request(&app, "GET", "/sanctions/hits", &app.pm(), None).await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    let hits = open_hits(&app).await;
    assert_eq!(hits.len(), 1);
    let hit = &hits[0];
    assert_eq!(hit["subject_kind"], "lead_patient");
    assert_eq!(hit["match_details"]["dob"], "year");
    assert_eq!(hit["list_entry"]["eu_reference"], "EU.9001.01");
    assert_eq!(hit["list_entry"]["regulations"][0]["programme"], "UKR");
    assert!(
        hit["list_entry"]["regulations"][0]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://eur-lex.europa.eu/")
    );
    assert_eq!(hit["current_subject"]["last_name"], "Korneev");
    let hit_id = hit["id"].as_str().unwrap().to_string();

    let (code, _) = request(
        &app,
        "POST",
        &format!("/sanctions/hits/{hit_id}/decision"),
        &app.pm(),
        Some(json!({ "decision": "false_positive", "reason": "Different person entirely" })),
    )
    .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    let (code, body) = request(
        &app,
        "POST",
        &format!("/sanctions/hits/{hit_id}/decision"),
        &app.ceo(),
        Some(json!({ "decision": "false_positive", "reason": "short" })),
    )
    .await;
    assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (code, body) = request(
        &app,
        "POST",
        &format!("/sanctions/hits/{hit_id}/decision"),
        &app.ceo(),
        Some(json!({ "decision": "false_positive", "reason": "Born in another city, passport checked" })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "false_positive");
    assert_eq!(body["decided_by_name"], "Clara Chefin");

    let status = lead_status(&app, lead_id).await;
    assert_eq!(status["screening"], "clear", "{status}");
    assert_eq!(enhanced_check(&app, lead_id).await["reasons"], json!([]));
    let (_, body) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/qualify"),
        &app.pm(),
        Some(json!({ "status": "qualified" })),
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");
    let (_, body) = request(
        &app,
        "POST",
        &format!("/documents/{patient_form}/mark-signed"),
        &app.pm(),
        Some(json!({ "compliance_kind": "other" })),
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");
    gmed_server::sanctions::screening::screen_lead(&app.suite.state, lead_id)
        .await
        .unwrap();
    assert!(open_hits(&app).await.is_empty());

    let (code, body) = request(
        &app,
        "POST",
        &format!("/sanctions/hits/{hit_id}/decision"),
        &app.ceo(),
        Some(json!({ "decision": "confirmed", "reason": "Changed my mind about it" })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_hit_decided");

    sqlx::query("UPDATE leads SET date_of_birth = DATE '1961-03-14' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let status = lead_status(&app, lead_id).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    let hits = open_hits(&app).await;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["match_details"]["dob"], "exact");
    let confirmed_id = hits[0]["id"].as_str().unwrap().to_string();
    let (code, body) = request(
        &app,
        "POST",
        &format!("/sanctions/hits/{confirmed_id}/decision"),
        &app.ceo(),
        Some(
            json!({ "decision": "confirmed", "reason": "Name, birth date and citizenship match" }),
        ),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");

    let (code, body) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/qualify"),
        &app.pm(),
        Some(json!({ "status": "qualified" })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_confirmed");
    assert_eq!(body["permanent"], true);
    let (code, body) = request(
        &app,
        "POST",
        "/framework-contracts",
        &app.ceo(),
        Some(json!({ "lead_id": lead_id.to_string(), "status": "signed" })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_confirmed");
    let patient_form = insert_patient_form(&app, lead_id).await;
    let (code, body) = request(
        &app,
        "POST",
        &format!("/documents/{patient_form}/mark-signed"),
        &app.pm(),
        Some(json!({ "compliance_kind": "other" })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_confirmed");
    let signed: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT signed_at FROM documents WHERE id = $1")
            .bind(patient_form)
            .fetch_one(app.pool())
            .await
            .unwrap();
    assert!(signed.is_none());
    assert_consent_and_identity_free(&app, lead_id).await;
    let status = lead_status(&app, lead_id).await;
    assert_eq!(status["screening"], "confirmed");
    assert_eq!(
        enhanced_check(&app, lead_id).await,
        json!({ "required": true, "reasons": ["patient_sanctioned"], "countries": [] })
    );
    let reopened = sqlx::query("UPDATE sanctions_hits SET status = 'open', decided_by = NULL, decided_at = NULL, decision_reason = NULL WHERE id = $1")
        .bind(Uuid::parse_str(&confirmed_id).unwrap())
        .execute(app.pool())
        .await;
    assert!(reopened.is_err());

    let decisions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'sanctions_hit_decided'")
            .fetch_one(app.pool())
            .await
            .unwrap();
    assert_eq!(decisions, 2);
}

async fn insert_patient_form(app: &TestApp, lead_id: Uuid) -> Uuid {
    let document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
               id, lead_id, auto_name, original_filename, art, category,
               status, visibility, is_medical, mime_type, generated_template_id,
               version_root_document_id, version_number, uploaded_by
           ) VALUES (
               $1, $2, 'Patientenformular', 'Patientenformular.pdf', 'lead_self_disclosure',
               'administrative', 'active', 'internal', false, 'application/pdf',
               'lead_self_disclosure', $1, 1, $3
           )"#,
    )
    .bind(document_id)
    .bind(lead_id)
    .bind(app.pm_id)
    .execute(app.pool())
    .await
    .unwrap();
    document_id
}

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

async fn assert_consent_and_identity_free(app: &TestApp, lead_id: Uuid) {
    let consent =
        insert_lead_document(app, lead_id, "privacy_consents", Some("privacy_consents")).await;
    let identity = insert_lead_document(app, lead_id, "passport", None).await;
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
    for (document, kind) in [(consent, "dsgvo"), (identity, "identity")] {
        let (code, body) = request(
            app,
            "POST",
            &format!("/documents/{document}/mark-signed"),
            &app.pm(),
            Some(json!({ "compliance_kind": kind })),
        )
        .await;
        assert!(not_a_gate_block(&body), "{kind}: {body}");
        assert_ne!(body["error"], "risk_review_required", "{kind}: {body}");
        if kind == "dsgvo" {
            assert_eq!(code, StatusCode::CONFLICT, "{kind}: {body}");
            assert_eq!(
                body["error"], "signature_evidence_required",
                "{kind}: {body}"
            );
        } else {
            assert_eq!(code, StatusCode::OK, "{kind}: {body}");
        }
    }
}

fn not_a_gate_block(body: &Value) -> bool {
    let code = body["error"].as_str().unwrap_or_default();
    !code.starts_with("sanctions_") && code != "blocked_country"
}

#[tokio::test]
async fn guardians_of_minors_and_patients_are_screened() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let guardian_id = Uuid::new_v4();
    let minor = insert_lead(
        &app,
        "Mila",
        "Beispiel",
        Some("2016-04-04"),
        &[],
        json!([
            { "id": guardian_id, "name": "Testomir Korneev", "relation": "Father", "birth_date": "1961-03-14" },
            { "id": Uuid::new_v4(), "name": "Zorana Miletich", "relation": "Aunt" }
        ]),
    )
    .await;
    let status = lead_status(&app, minor).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    let hits = open_hits(&app).await;
    assert_eq!(hits.len(), 1, "only the parent is screened: {hits:?}");
    assert_eq!(hits[0]["subject_kind"], "lead_guardian");
    assert_eq!(hits[0]["current_subject"]["relation"], "Father");

    let adult = insert_lead(
        &app,
        "Max",
        "Beispiel",
        Some("1980-04-04"),
        &[],
        json!([{ "id": Uuid::new_v4(), "name": "Testomir Korneev", "relation": "Father" }]),
    )
    .await;
    assert_eq!(lead_status(&app, adult).await["screening"], "clear");

    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender,
                                 lifecycle_status, is_active, created_by, languages)
           VALUES ($1, 'Zorana', 'Miletić-Bauer', DATE '1978-06-01', 'female',
                   'active', true, $2, ARRAY['de']::text[])
           RETURNING id"#,
    )
    .bind(format!(
        "P-SAN-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    ))
    .bind(app.pm_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    gmed_server::sanctions::screening::process_queue(&app.suite.state)
        .await
        .unwrap();
    let patient_hits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sanctions_hits WHERE patient_id = $1 AND status = 'open'",
    )
    .bind(patient_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(patient_hits, 1);
    let (code, body) = request(
        &app,
        "POST",
        &format!("/patients/{patient_id}/order-intakes"),
        &app.pm(),
        Some(json!({})),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");

    let (code, flags) = request(&app, "GET", "/sanctions/leads/flags", &app.sales(), None).await;
    assert_eq!(code, StatusCode::OK, "{flags}");
    assert!(
        flags
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag["lead_id"] == json!(minor) && flag["flag"] == "review_pending")
    );
}

#[tokio::test]
async fn cabinet_data_reopens_a_parents_decision_and_an_adults_representative_is_screened() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let father = Uuid::new_v4();
    let minor = insert_lead(
        &app,
        "Mila",
        "Beispiel",
        Some("2016-04-04"),
        &[],
        json!([{ "id": father, "name": "Testomir Korneev", "relation": "father" }]),
    )
    .await;
    let status = lead_status(&app, minor).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    let hits = open_hits(&app).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0]["subject_kind"], "lead_guardian");
    let (code, body) = request(
        &app,
        "POST",
        &format!(
            "/sanctions/hits/{}/decision",
            hits[0]["id"].as_str().unwrap()
        ),
        &app.ceo(),
        Some(json!({ "decision": "false_positive", "reason": "Another person, passport checked" })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(lead_status(&app, minor).await["screening"], "clear");
    assert!(!lead_is_queued(&app, minor).await);

    sqlx::query(
        r#"INSERT INTO lead_representatives
               (lead_id, contact_id, role, contact_origin, first_name, last_name, citizenships)
           VALUES ($1, $2, 'legal_representative', 'staff', 'Testomir', 'Korneev', ARRAY['UA'])"#,
    )
    .bind(minor)
    .bind(father)
    .execute(app.pool())
    .await
    .unwrap();
    assert!(lead_is_queued(&app, minor).await);
    let status = lead_status(&app, minor).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    assert_eq!(status["open_hits"], 1, "{status}");
    let hits = open_hits(&app).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0]["subject_kind"], "lead_guardian");
    assert_eq!(
        hits[0]["current_subject"]["citizenships"],
        json!(["UA"]),
        "{hits:?}"
    );
    let references: Vec<(String, String)> = sqlx::query_as(
        "SELECT subject_ref, status FROM sanctions_hits WHERE lead_id = $1 ORDER BY created_at",
    )
    .bind(minor)
    .fetch_all(app.pool())
    .await
    .unwrap();
    assert_eq!(
        references,
        vec![
            (father.to_string(), "false_positive".to_string()),
            (father.to_string(), "open".to_string()),
        ]
    );
    assert!(!lead_is_queued(&app, minor).await);
    sqlx::query("DELETE FROM lead_representatives WHERE lead_id = $1")
        .bind(minor)
        .execute(app.pool())
        .await
        .unwrap();
    assert!(lead_is_queued(&app, minor).await);

    let agent = Uuid::new_v4();
    let adult = insert_lead(
        &app,
        "Max",
        "Beispiel",
        Some("1980-04-04"),
        &[],
        json!([{ "id": agent, "name": "Testomir Korneev", "relation": "representative" }]),
    )
    .await;
    assert_eq!(lead_status(&app, adult).await["screening"], "clear");
    sqlx::query(
        r#"INSERT INTO lead_representatives
               (lead_id, contact_id, role, contact_origin, first_name, last_name)
           VALUES ($1, $2, 'authorised_representative', 'portal', 'Testomir', 'Korneev')"#,
    )
    .bind(adult)
    .bind(agent)
    .execute(app.pool())
    .await
    .unwrap();
    let status = lead_status(&app, adult).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    let represented: (String, String, Option<String>) = sqlx::query_as(
        r#"SELECT subject_kind, subject_ref, subject_snapshot ->> 'relation'
           FROM sanctions_hits WHERE lead_id = $1 AND status = 'open'"#,
    )
    .bind(adult)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(
        represented,
        (
            "lead_guardian".to_string(),
            agent.to_string(),
            Some("authorised_representative".to_string())
        )
    );
}

async fn lead_is_queued(app: &TestApp, lead_id: Uuid) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sanctions_screening_queue
                        WHERE subject_type = 'lead' AND subject_id = $1)",
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap()
}

#[tokio::test]
async fn an_organisation_payer_is_queued_and_screened_as_an_organisation() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let lead_id = insert_lead(
        &app,
        "Anna",
        "Beispiel",
        Some("1990-02-02"),
        &["DE"],
        json!([]),
    )
    .await;
    assert_eq!(lead_status(&app, lead_id).await["screening"], "clear");
    assert!(!lead_is_queued(&app, lead_id).await);
    let declaration = format!("/leads/{lead_id}/payer-declaration");
    let company = |name: &str| {
        json!({
            "payer_kind": "third_party",
            "payer_type": "company",
            "organisation_name": name,
            "source_of_funds": "business_income",
            "street": "Hafenstr. 1",
            "zip": "3030",
            "city": "Limassol",
            "country": "CY"
        })
    };

    let (code, body) = request(
        &app,
        "POST",
        &declaration,
        &app.pm(),
        Some(json!({
            "payer_kind": "third_party",
            "first_name": "Polartek",
            "last_name": "Shipping",
            "source_of_funds": "savings"
        })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert!(lead_is_queued(&app, lead_id).await);
    assert_eq!(lead_status(&app, lead_id).await["screening"], "clear");

    let (code, body) = request(
        &app,
        "POST",
        &declaration,
        &app.pm(),
        Some(company("Polartek Shipping LLC")),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert!(
        lead_is_queued(&app, lead_id).await,
        "a change of the payer type and the organisation name queues the lead"
    );
    let status = lead_status(&app, lead_id).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    let hits = open_hits(&app).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    let hit = &hits[0];
    assert_eq!(hit["subject_kind"], "lead_payer");
    assert_eq!(hit["subject_snapshot"]["organisation"], true, "{hit}");
    let subject = &hit["current_subject"];
    assert_eq!(subject["organisation"], true, "{hit}");
    assert_eq!(subject["first_name"], "", "{hit}");
    assert_eq!(subject["last_name"], "Polartek Shipping LLC", "{hit}");
    assert!(subject["date_of_birth"].is_null(), "{hit}");
    assert_eq!(subject["citizenships"], json!([]), "{hit}");
    assert_eq!(subject["residence"], json!(["CY"]), "{hit}");

    let (code, body) = request(
        &app,
        "POST",
        &declaration,
        &app.pm(),
        Some(company("Nordwind Logistik GmbH")),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert!(lead_is_queued(&app, lead_id).await);
    lead_status(&app, lead_id).await;
    let still_matches: bool =
        sqlx::query_scalar("SELECT still_matches FROM sanctions_hits WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(app.pool())
            .await
            .unwrap();
    assert!(!still_matches);
}

#[tokio::test]
async fn blocked_country_needs_the_ceo_to_lift_it_for_the_lead() {
    let Some(app) = test_app().await else {
        return;
    };
    let lead_id = insert_lead(
        &app,
        "Anna",
        "Beispiel",
        Some("1990-02-02"),
        &["DE", "RU"],
        json!([]),
    )
    .await;
    let status = lead_status(&app, lead_id).await;
    assert_eq!(status["country"]["blocking"], json!(["RU"]), "{status}");
    assert_eq!(status["screening"], "not_screened");

    let (code, body) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/qualify"),
        &app.pm(),
        Some(json!({ "status": "qualified" })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "blocked_country");
    assert_eq!(body["countries"], json!(["RU"]));
    let (code, order) = request(
        &app,
        "POST",
        "/orders",
        &app.pm(),
        Some(json!({ "source_lead_id": lead_id })),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{order}");
    let order_id = order["id"].as_str().unwrap().to_string();
    let (_, body) = request(
        &app,
        "POST",
        &format!("/orders/{order_id}/commercial-basis"),
        &app.pm(),
        Some(json!({ "needs_description": "Check-up" })),
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");
    let (code, body) = request(
        &app,
        "POST",
        &format!("/orders/{order_id}/commercial-basis"),
        &app.pm(),
        Some(json!({ "signed_agency": true })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "blocked_country");
    let order_uuid = Uuid::parse_str(&order_id).unwrap();
    let mut paper = Vec::new();
    for (template, name) in [
        ("single_order", "Einzelauftrag"),
        ("lead_self_disclosure", "Patientenformular"),
    ] {
        let document_id = Uuid::new_v4();
        sqlx::query(
            r#"INSERT INTO documents (
                   id, lead_id, order_id, auto_name, original_filename, art, category,
                   status, visibility, is_medical, mime_type, generated_template_id,
                   version_root_document_id, version_number, uploaded_by
               ) VALUES (
                   $1, $2, $3, $4, $5, $6, 'administrative',
                   'active', 'internal', false, 'application/pdf', $6, $1, 1, $7
               )"#,
        )
        .bind(document_id)
        .bind(lead_id)
        .bind(order_uuid)
        .bind(name)
        .bind(format!("{name}.pdf"))
        .bind(template)
        .bind(app.pm_id)
        .execute(app.pool())
        .await
        .unwrap();
        paper.push(document_id);
    }
    let (code, body) = request(
        &app,
        "POST",
        &format!("/documents/{}/paper-signature", paper[0]),
        &app.pm(),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "blocked_country");
    let (_, body) = request(
        &app,
        "POST",
        &format!("/documents/{}/paper-signature", paper[1]),
        &app.pm(),
        None,
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");
    let (code, body) = request(
        &app,
        "POST",
        &format!("/documents/{}/mark-signed", paper[0]),
        &app.pm(),
        Some(json!({ "compliance_kind": "other" })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "blocked_country");
    let (_, body) = request(
        &app,
        "POST",
        &format!("/documents/{}/mark-signed", paper[1]),
        &app.pm(),
        Some(json!({ "compliance_kind": "other" })),
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");

    let (code, _) = request(
        &app,
        "POST",
        "/admin/settings/blocked_countries",
        &app.it_admin(),
        Some(json!({ "value": "[]" })),
    )
    .await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    let (code, _) = request(
        &app,
        "PUT",
        "/sanctions/settings/blocked-countries",
        &app.pm(),
        Some(json!({ "countries": [] })),
    )
    .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    let (code, _) = request(
        &app,
        "PUT",
        "/sanctions/settings/blocked-countries",
        &app.ceo(),
        Some(json!({ "countries": ["Russia"] })),
    )
    .await;
    assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);

    let (code, _) = request(
        &app,
        "POST",
        &format!("/sanctions/leads/{lead_id}/country-override"),
        &app.pm(),
        Some(json!({ "reason": "Patient lives in Germany for years" })),
    )
    .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    let (code, _) = request(
        &app,
        "POST",
        &format!("/sanctions/leads/{lead_id}/country-override"),
        &app.ceo(),
        Some(json!({ "reason": " " })),
    )
    .await;
    assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
    let (code, lift) = request(
        &app,
        "POST",
        &format!("/sanctions/leads/{lead_id}/country-override"),
        &app.ceo(),
        Some(json!({ "reason": "Patient lives in Germany for years" })),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{lift}");
    let status = lead_status(&app, lead_id).await;
    assert_eq!(status["country"]["blocking"], json!([]), "{status}");
    assert_eq!(status["country"]["lift"]["lifted_by_name"], "Clara Chefin");
    assert_eq!(
        status["country"]["lift"]["reason"],
        "Patient lives in Germany for years"
    );
    let (_, body) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/qualify"),
        &app.pm(),
        Some(json!({ "status": "qualified" })),
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");
    let (_, body) = request(
        &app,
        "POST",
        &format!("/orders/{order_id}/commercial-basis"),
        &app.pm(),
        Some(json!({ "signed_agency": true })),
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");

    let (code, body) = request(
        &app,
        "PUT",
        "/sanctions/settings/blocked-countries",
        &app.ceo(),
        Some(json!({ "countries": ["ru", "BY"] })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["blocked_countries"], json!(["BY", "RU"]));
    sqlx::query("UPDATE leads SET country = 'BY' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    let status = lead_status(&app, lead_id).await;
    assert_eq!(status["country"]["blocking"], json!(["BY"]), "{status}");

    let override_id = lift["id"].as_str().unwrap();
    let (code, body) = request(
        &app,
        "POST",
        &format!("/sanctions/country-overrides/{override_id}/revoke"),
        &app.ceo(),
        Some(json!({ "reason": "Residence moved to a blocked country" })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let status = lead_status(&app, lead_id).await;
    assert_eq!(
        status["country"]["blocking"],
        json!(["BY", "RU"]),
        "{status}"
    );
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action IN ('sanctions_country_block_lifted', 'sanctions_country_block_lift_revoked', 'sanctions_blocked_countries_updated')",
    )
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(audited, 3);
}

#[tokio::test]
async fn screening_results_follow_the_lead_retention() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let lead_id = insert_lead(&app, "Testomir", "Korneev", None, &[], json!([])).await;
    assert_eq!(
        lead_status(&app, lead_id).await["screening"],
        "review_pending"
    );
    let hits: i64 = sqlx::query_scalar("SELECT count(*) FROM sanctions_hits WHERE lead_id = $1")
        .bind(lead_id)
        .fetch_one(app.pool())
        .await
        .unwrap();
    assert_eq!(hits, 1);

    let (code, body) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/failed-flow"),
        &app.pm(),
        Some(json!({ "resolution": "delete", "reason": "not_our_lead" })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sanctions_hits WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_one(app.pool())
            .await
            .unwrap();
    assert_eq!(remaining, 0);
    let notifications: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_notifications WHERE kind = 'sanctions_possible_match'",
    )
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(notifications, 0);
}

async fn risk_assessment(app: &TestApp, lead_id: Uuid) -> Value {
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

async fn assert_an_open_hit_changes_nothing(app: &TestApp, lead_id: Uuid) {
    let assessment = risk_assessment(app, lead_id).await;
    assert!(
        assessment["triggers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|trigger| trigger["key"] != "T16"),
        "{assessment}"
    );
    assert_eq!(assessment["knockout"], false, "{assessment}");
    assert_eq!(assessment["level"], 1, "{assessment}");
    for block in ["A", "K", "L"] {
        assert_eq!(
            assessment["blocks"][block]["open"], false,
            "{block}: {assessment}"
        );
    }
    let check = enhanced_check(app, lead_id).await;
    assert_eq!(check["required"], false, "{check}");
    assert_eq!(
        check["reasons"],
        json!(["sanctions_review_pending"]),
        "{check}"
    );
    let (code, body) = qualify(app, lead_id).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending", "{body}");
}

async fn assert_a_confirmed_hit_is_a_knockout(
    app: &TestApp,
    lead_id: Uuid,
    subject: &str,
    reason: &str,
) {
    let assessment = risk_assessment(app, lead_id).await;
    assert!(
        assessment["triggers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|trigger| trigger["key"] == "T16" && trigger["subject"] == subject),
        "{assessment}"
    );
    assert_eq!(assessment["knockout"], true, "{assessment}");
    assert_eq!(assessment["level"], 3, "{assessment}");
    for block in ["A", "K", "L"] {
        assert_eq!(
            assessment["blocks"][block]["open"], true,
            "{block}: {assessment}"
        );
    }
    let check = enhanced_check(app, lead_id).await;
    assert_eq!(check["required"], true, "{check}");
    assert!(
        check["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|known| known == reason),
        "{check}"
    );
}

#[tokio::test]
async fn an_open_hit_only_holds_and_only_a_confirmed_hit_is_a_knockout() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let lead_id = insert_lead(
        &app,
        "Testomir",
        "Korneev",
        Some("1961-11-30"),
        &[],
        json!([]),
    )
    .await;
    let status = lead_status(&app, lead_id).await;
    assert_eq!(status["open_hits"], 1, "{status}");

    let (code, started) = request(
        &app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{started}");
    assert_an_open_hit_changes_nothing(&app, lead_id).await;

    sqlx::query(
        r#"UPDATE lead_risk_assessments
           SET triggers = triggers || jsonb_build_array(jsonb_build_object(
                   'key', 'T16', 'subject', 'patient', 'variant', NULL, 'points', 0,
                   'knockout', true, 'first_fired_at', now(), 'last_fired_at', now(),
                   'active', true)),
               knockout = true, level = 3
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    assert_an_open_hit_changes_nothing(&app, lead_id).await;
    let after = risk_assessment(&app, lead_id).await;
    assert!(
        after["history"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["kind"] == "trigger_withdrawn"),
        "{after}"
    );

    let hit_id = open_hits(&app)
        .await
        .into_iter()
        .find(|hit| hit["lead_id"] == json!(lead_id))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    decide(
        &app,
        &hit_id,
        "confirmed",
        "Same name, date and place of birth as the EU entry",
    )
    .await;
    assert_a_confirmed_hit_is_a_knockout(&app, lead_id, "patient", "patient_sanctioned").await;
    let confirmed = risk_assessment(&app, lead_id).await;
    let raised = confirmed["history"]
        .as_array()
        .unwrap()
        .iter()
        .rfind(|event| event["kind"] == "raised")
        .cloned()
        .unwrap_or_else(|| panic!("no raise: {confirmed}"));
    assert_eq!(raised["cause"], "hit_decision");
    assert_eq!(raised["actor"], json!(app.ceo_id));
    assert_eq!(confirmed["sanctions_confirmed"], true, "{confirmed}");
}

#[tokio::test]
async fn a_lead_with_a_hit_is_listed_under_blocked_countries_too() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let lead_id = insert_lead(
        &app,
        "Testomir",
        "Korneev",
        Some("1961-11-30"),
        &["RU"],
        json!([]),
    )
    .await;
    let status = lead_status(&app, lead_id).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    assert_eq!(status["country"]["blocking"], json!(["RU"]), "{status}");

    let listed = |items: &Value| {
        items["leads"]
            .as_array()
            .unwrap_or_else(|| panic!("no list: {items}"))
            .iter()
            .find(|item| item["lead_id"] == json!(lead_id))
            .cloned()
    };
    let (code, blocks) = request(&app, "GET", "/sanctions/country-blocks", &app.ceo(), None).await;
    assert_eq!(code, StatusCode::OK, "{blocks}");
    let item = listed(&blocks).unwrap_or_else(|| panic!("not listed: {blocks}"));
    assert_eq!(item["flag"], "blocked_country", "{item}");
    assert_eq!(item["blocking"], json!(["RU"]), "{item}");

    let (code, body) = request(
        &app,
        "POST",
        &format!("/sanctions/leads/{lead_id}/country-override"),
        &app.ceo(),
        Some(json!({ "reason": "Resident in Germany since 2001, checked" })),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{body}");
    let (_, blocks) = request(&app, "GET", "/sanctions/country-blocks", &app.ceo(), None).await;
    assert_eq!(listed(&blocks).unwrap()["flag"], "country_lifted");
    let (code, body) = qualify(&app, lead_id).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");

    let (code, flags) = request(&app, "GET", "/sanctions/leads/flags", &app.pm(), None).await;
    assert_eq!(code, StatusCode::OK, "{flags}");
    let mine: Vec<&Value> = flags
        .as_array()
        .unwrap()
        .iter()
        .filter(|flag| flag["lead_id"] == json!(lead_id))
        .collect();
    assert_eq!(mine.len(), 1, "{flags}");
    assert_eq!(mine[0]["flag"], "review_pending");
}

async fn set_payment_route(app: &TestApp, lead_id: Uuid, bank_name: &str, account_country: &str) {
    let updated = sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payment_method = 'bank_transfer', bank_name = $2, account_country = $3,
               updated_at = now()
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(bank_name)
    .bind(account_country)
    .execute(app.pool())
    .await
    .unwrap();
    assert_eq!(updated.rows_affected(), 1);
}

async fn declare_payer(app: &TestApp, lead_id: Uuid, body: Value) {
    let (code, response) = request(
        app,
        "POST",
        &format!("/leads/{lead_id}/payer-declaration"),
        &app.pm(),
        Some(body),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{response}");
}

async fn t16_subjects(app: &TestApp, lead_id: Uuid) -> Vec<String> {
    let (code, body) = request(
        app,
        "POST",
        &format!("/leads/{lead_id}/risk-assessment/restart"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let mut subjects: Vec<String> = body["triggers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|trigger| trigger["key"] == "T16")
        .map(|trigger| trigger["subject"].as_str().unwrap_or_default().to_string())
        .collect();
    subjects.sort();
    subjects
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

async fn decide(app: &TestApp, hit_id: &str, decision: &str, reason: &str) {
    let (code, body) = request(
        app,
        "POST",
        &format!("/sanctions/hits/{hit_id}/decision"),
        &app.ceo(),
        Some(json!({ "decision": decision, "reason": reason })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn the_bank_of_the_payment_route_is_screened_held_and_decided_like_any_hit() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;

    let own = insert_lead(
        &app,
        "Anna",
        "Muster",
        Some("1990-02-02"),
        &["DE"],
        json!([]),
    )
    .await;
    declare_payer(
        &app,
        own,
        json!({ "payer_kind": "self", "source_of_funds": "employment" }),
    )
    .await;
    lead_status(&app, own).await;
    set_payment_route(&app, own, "Testgrad Commerce Bank", "RU").await;
    assert!(
        lead_is_queued(&app, own).await,
        "a change of the bank queues the lead"
    );
    let status = lead_status(&app, own).await;
    assert_eq!(status["screening"], "clear", "{status}");
    assert_eq!(status["country"]["found"], json!([]), "{status}");

    let paid = insert_lead(
        &app,
        "Ben",
        "Muster",
        Some("1985-03-03"),
        &["DE"],
        json!([]),
    )
    .await;
    declare_payer(
        &app,
        paid,
        json!({
            "payer_kind": "third_party",
            "first_name": "Viktor",
            "last_name": "Zahler",
            "source_of_funds": "savings"
        }),
    )
    .await;
    set_payment_route(&app, paid, "Deutsche Bank AG", "DE").await;
    assert_eq!(lead_status(&app, paid).await["screening"], "clear");

    let (code, body) = upload_list(&app, &app.ceo(), SYNTHETIC_BANK_LIST).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["outcome"]["result"], "imported", "{body}");
    assert_eq!(body["outcome"]["entries"], 5);
    assert_eq!(body["rescreen"]["new_hits"], 1, "{body}");
    let status = lead_status(&app, own).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    assert_eq!(
        status["sanctions_block"]["code"],
        "sanctions_review_pending"
    );
    assert_eq!(lead_status(&app, paid).await["screening"], "clear");
    let hits = open_hits(&app).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    let own_hit = hits[0].clone();
    assert_eq!(own_hit["subject_kind"], "lead_bank", "{own_hit}");
    assert_eq!(own_hit["subject_ref"], "patient-bank", "{own_hit}");
    assert_eq!(own_hit["lead_id"], json!(own));
    assert_eq!(own_hit["owner_name"], "Anna Muster");
    assert_eq!(own_hit["list_logical_id"], "900301");
    assert_eq!(own_hit["list_entry"]["subject_type"], "entity");
    let subject = &own_hit["current_subject"];
    assert_eq!(subject["organisation"], true, "{own_hit}");
    assert_eq!(subject["last_name"], "Testgrad Commerce Bank", "{own_hit}");
    assert_eq!(subject["residence"], json!(["RU"]), "{own_hit}");
    assert_eq!(subject["relation"], "patient_bank", "{own_hit}");
    assert_eq!(
        own_hit["subject_snapshot"]["last_name"],
        "Testgrad Commerce Bank"
    );
    let notifications: Vec<(String, String)> = sqlx::query_as(
        "SELECT title, COALESCE(body, '') FROM user_notifications WHERE user_id = $1 AND kind = 'sanctions_possible_match'",
    )
    .bind(app.ceo_id)
    .fetch_all(app.pool())
    .await
    .unwrap();
    assert_eq!(notifications.len(), 1);
    for (title, body) in &notifications {
        for name in ["Testgrad", "Muster"] {
            assert!(
                !title.contains(name) && !body.contains(name),
                "{title} {body}"
            );
        }
    }

    set_payment_route(&app, paid, "PAO Testgradkommerzbank", "RU").await;
    assert!(lead_is_queued(&app, paid).await);
    assert_eq!(lead_status(&app, paid).await["screening"], "review_pending");
    let payer_hit = open_hits(&app)
        .await
        .into_iter()
        .find(|hit| hit["lead_id"] == json!(paid))
        .unwrap();
    assert_eq!(payer_hit["subject_kind"], "lead_bank");
    assert_eq!(payer_hit["subject_ref"], "payer-bank");
    assert_eq!(payer_hit["current_subject"]["relation"], "payer_bank");
    assert!(
        open_hits(&app)
            .await
            .iter()
            .all(|hit| hit["subject_kind"] == "lead_bank")
    );

    for lead in [own, paid] {
        let (code, body) = qualify(&app, lead).await;
        assert_eq!(code, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "sanctions_review_pending");
    }

    for lead in [own, paid] {
        assert!(t16_subjects(&app, lead).await.is_empty());
        assert_an_open_hit_changes_nothing(&app, lead).await;
    }

    decide(
        &app,
        own_hit["id"].as_str().unwrap(),
        "false_positive",
        "Other bank: BIC and seat in Germany checked",
    )
    .await;
    let status = lead_status(&app, own).await;
    assert_eq!(status["screening"], "clear", "{status}");
    assert!(t16_subjects(&app, own).await.is_empty());
    let (_, body) = qualify(&app, own).await;
    assert!(not_a_gate_block(&body), "{body}");
    set_payment_route(&app, own, "Testgrad Commerce Bank", "RU").await;
    assert_eq!(lead_status(&app, own).await["screening"], "clear");

    decide(
        &app,
        payer_hit["id"].as_str().unwrap(),
        "confirmed",
        "Listed bank, same name and seat as the EU entry",
    )
    .await;
    let status = lead_status(&app, paid).await;
    assert_eq!(status["screening"], "confirmed", "{status}");
    let (code, body) = qualify(&app, paid).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_confirmed");
    assert_eq!(t16_subjects(&app, paid).await, vec!["payer"]);
    assert_a_confirmed_hit_is_a_knockout(&app, paid, "payer", "payer_sanctioned").await;

    set_payment_route(&app, paid, "Deutsche Bank AG", "DE").await;
    assert_eq!(lead_status(&app, paid).await["screening"], "confirmed");
}

fn bank_list_version(generated: &str, file_id: &str, renamed: bool) -> String {
    let xml = SYNTHETIC_BANK_LIST
        .replace("2026-10-10T18:00:00.000+02:00", generated)
        .replace(
            "globalFileId=\"990002\"",
            &format!("globalFileId=\"{file_id}\""),
        );
    if renamed {
        xml.replace("Testgrad", "Zentralgrad")
            .replace("Тестград", "Центральград")
    } else {
        xml
    }
}

async fn hits_with_status(app: &TestApp, status: &str) -> (Vec<Value>, Value) {
    let (code, body) = request(
        app,
        "GET",
        &format!("/sanctions/hits?status={status}"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    (
        body["hits"].as_array().unwrap().clone(),
        body["counts"].clone(),
    )
}

async fn hit_of(app: &TestApp, lead_id: Uuid) -> (String, String) {
    sqlx::query_as(
        "SELECT id::text, status FROM sanctions_hits WHERE lead_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap()
}

async fn bank_lead(app: &TestApp, last_name: &str, bank: &str) -> Uuid {
    let lead = insert_lead(
        app,
        "Anna",
        last_name,
        Some("1990-02-02"),
        &["DE"],
        json!([]),
    )
    .await;
    declare_payer(
        app,
        lead,
        json!({ "payer_kind": "self", "source_of_funds": "employment" }),
    )
    .await;
    set_payment_route(app, lead, bank, "RU").await;
    screen_queue(app).await;
    lead
}

#[tokio::test]
async fn an_unchanged_subject_that_no_longer_matches_closes_its_open_hit() {
    let Some(app) = test_app().await else {
        return;
    };
    let (code, body) = upload_list(&app, &app.ceo(), SYNTHETIC_BANK_LIST).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["outcome"]["result"], "imported", "{body}");

    let unchanged = bank_lead(&app, "Unverändert", "Testgrad Commerce Bank").await;
    let renamed = bank_lead(&app, "Umbenannt", "Testgrad Commerce Bank").await;
    let confirmed = bank_lead(&app, "Bestätigt", "Testgrad Commerce Bank").await;
    let cleared = bank_lead(&app, "Geklärt", "Testgrad Commerce Bank").await;
    for lead in [unchanged, renamed, confirmed, cleared] {
        assert_eq!(hit_of(&app, lead).await.1, "open");
    }
    let (confirmed_hit, _) = hit_of(&app, confirmed).await;
    decide(
        &app,
        &confirmed_hit,
        "confirmed",
        "Listed bank, same name and seat",
    )
    .await;
    let (cleared_hit, _) = hit_of(&app, cleared).await;
    decide(
        &app,
        &cleared_hit,
        "false_positive",
        "Other bank, BIC and seat checked",
    )
    .await;
    let (unchanged_hit, _) = hit_of(&app, unchanged).await;
    let (renamed_hit, _) = hit_of(&app, renamed).await;

    set_payment_route(&app, renamed, "Deutsche Bank AG", "DE").await;
    screen_queue(&app).await;
    assert_eq!(
        hit_of(&app, renamed).await,
        (renamed_hit.clone(), "open".into())
    );

    let (code, body) = upload_list(
        &app,
        &app.ceo(),
        &bank_list_version("2026-10-20T18:00:00.000+02:00", "990003", true),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["outcome"]["result"], "imported", "{body}");

    assert_eq!(
        hit_of(&app, unchanged).await,
        (unchanged_hit.clone(), "no_longer_matches".into())
    );
    assert_eq!(hit_of(&app, renamed).await.1, "open");
    assert_eq!(hit_of(&app, confirmed).await.1, "confirmed");
    assert_eq!(hit_of(&app, cleared).await.1, "false_positive");

    let (closed, counts) = hits_with_status(&app, "no_longer_matches").await;
    assert_eq!(closed.len(), 1, "{closed:?}");
    assert_eq!(closed[0]["id"], json!(unchanged_hit));
    assert!(closed[0]["decided_at"].is_string(), "{}", closed[0]);
    assert!(closed[0]["decided_by_name"].is_null(), "{}", closed[0]);
    assert_eq!(closed[0]["still_matches"], false);
    assert_eq!(counts["no_longer_matches"], 1, "{counts}");
    assert_eq!(counts["open"], 1, "{counts}");
    let unread: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_notifications WHERE entity_id = $1::uuid AND NOT is_read",
    )
    .bind(&unchanged_hit)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(unread, 0);
    let audits: Vec<(Option<Uuid>, Value)> = sqlx::query_as(
        "SELECT user_id, context FROM audit_log
         WHERE action = 'sanctions_hit_auto_closed' AND entity_id = $1::uuid",
    )
    .bind(&unchanged_hit)
    .fetch_all(app.pool())
    .await
    .unwrap();
    assert_eq!(audits.len(), 1, "{audits:?}");
    assert_eq!(audits[0].0, None);
    assert_eq!(audits[0].1["list_logical_id"], "900301", "{:?}", audits[0]);
    assert!(audits[0].1["old_score"].as_f64().unwrap() >= 0.9);
    assert_eq!(audits[0].1["lead_id"], json!(unchanged));
    assert!(audits[0].1.get("last_name").is_none());

    assert_eq!(lead_status(&app, unchanged).await["screening"], "clear");
    let (_, body) = qualify(&app, unchanged).await;
    assert!(not_a_gate_block(&body), "{body}");
    let (code, body) = qualify(&app, renamed).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");
    let (code, body) = qualify(&app, confirmed).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_confirmed");

    let (code, body) = request(
        &app,
        "POST",
        &format!("/sanctions/hits/{unchanged_hit}/decision"),
        &app.ceo(),
        Some(json!({ "decision": "confirmed", "reason": "Trying to decide a closed hit" })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");

    let dev = insert_lead(
        &app,
        "Dora",
        "Muster",
        Some("1980-01-01"),
        &["DE"],
        json!([]),
    )
    .await;
    declare_payer(
        &app,
        dev,
        json!({ "payer_kind": "self", "source_of_funds": "employment" }),
    )
    .await;
    set_payment_route(&app, dev, "Commerzbank AG", "DE").await;
    screen_queue(&app).await;
    let record = gmed_server::sanctions::screening::bank_subjects(
        dev,
        &[json!({ "payer_kind": "self", "bank_name": "Commerzbank AG", "account_country": "DE" })],
    )
    .remove(0);
    let fingerprint = gmed_server::sanctions::screening::subject_fingerprint(&record.subject);
    let dev_hit: Uuid = sqlx::query_scalar(
        r#"INSERT INTO sanctions_hits
               (subject_kind, lead_id, subject_ref, subject_snapshot, subject_fingerprint,
                list_version_id, list_logical_id, list_entry, entry_fingerprint, score,
                match_details)
           SELECT subject_kind, $2, subject_ref,
                  jsonb_set(subject_snapshot, '{last_name}', to_jsonb('Commerzbank AG'::text)),
                  $3, list_version_id, list_logical_id, list_entry, entry_fingerprint, 0.91,
                  match_details
           FROM sanctions_hits WHERE id = $1::uuid
           RETURNING id"#,
    )
    .bind(&unchanged_hit)
    .bind(dev)
    .bind(&fingerprint)
    .fetch_one(app.pool())
    .await
    .unwrap();
    let held: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sanctions_hits WHERE lead_id = $1 AND status = 'open'",
    )
    .bind(dev)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(held, 1);
    let queued = gmed_server::sanctions::screening::enqueue_open_hit_owners(app.pool())
        .await
        .unwrap();
    assert!(queued >= 1);
    assert!(lead_is_queued(&app, dev).await);
    gmed_server::sanctions::screening::enqueue_open_hit_owners(app.pool())
        .await
        .unwrap();
    screen_queue(&app).await;
    let status: String = sqlx::query_scalar("SELECT status FROM sanctions_hits WHERE id = $1")
        .bind(dev_hit)
        .fetch_one(app.pool())
        .await
        .unwrap();
    assert_eq!(status, "no_longer_matches");
    let (_, body) = qualify(&app, dev).await;
    assert!(not_a_gate_block(&body), "{body}");
    assert_eq!(hit_of(&app, renamed).await.1, "open");

    let (code, body) = upload_list(
        &app,
        &app.ceo(),
        &bank_list_version("2026-10-30T18:00:00.000+02:00", "990004", false),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let statuses: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM sanctions_hits WHERE lead_id = $1 ORDER BY created_at",
    )
    .bind(unchanged)
    .fetch_all(app.pool())
    .await
    .unwrap();
    assert_eq!(statuses, vec!["no_longer_matches", "open"]);
    assert_eq!(hit_of(&app, cleared).await.1, "false_positive");
}

async fn set_recipient(app: &TestApp, lead_id: Uuid, recipient: Value) {
    sqlx::query(
        r#"INSERT INTO lead_invoice_recipients
               (lead_id, recipient, recipient_is_payer, recipient_type, first_name, last_name,
                organisation_name, country)
           SELECT $1, r.recipient, r.recipient_is_payer, r.recipient_type, r.first_name,
                  r.last_name, r.organisation_name, r.country
           FROM jsonb_populate_record(NULL::lead_invoice_recipients, $2) r
           ON CONFLICT (lead_id) DO UPDATE SET
               recipient = EXCLUDED.recipient,
               recipient_is_payer = EXCLUDED.recipient_is_payer,
               recipient_type = EXCLUDED.recipient_type,
               first_name = EXCLUDED.first_name,
               last_name = EXCLUDED.last_name,
               organisation_name = EXCLUDED.organisation_name,
               country = EXCLUDED.country,
               updated_at = now()"#,
    )
    .bind(lead_id)
    .bind(recipient)
    .execute(app.pool())
    .await
    .unwrap();
}

async fn lead_hits(app: &TestApp, lead_id: Uuid) -> Vec<Value> {
    open_hits(app)
        .await
        .into_iter()
        .filter(|hit| hit["lead_id"] == json!(lead_id))
        .collect()
}

#[tokio::test]
async fn a_third_party_invoice_recipient_who_does_not_pay_is_screened_like_a_payer() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;

    let person_lead = insert_lead(
        &app,
        "Anna",
        "Muster",
        Some("1990-02-02"),
        &["DE"],
        json!([]),
    )
    .await;
    assert_eq!(lead_status(&app, person_lead).await["screening"], "clear");
    assert!(!lead_is_queued(&app, person_lead).await);
    set_recipient(
        &app,
        person_lead,
        json!({
            "recipient": "third_party",
            "recipient_is_payer": false,
            "recipient_type": "person",
            "first_name": "Testomir",
            "last_name": "Korneev",
            "country": "AT"
        }),
    )
    .await;
    assert!(
        lead_is_queued(&app, person_lead).await,
        "the recipient's answers queue the lead"
    );
    let status = lead_status(&app, person_lead).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    let hits = lead_hits(&app, person_lead).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    let person_hit = hits[0].clone();
    assert_eq!(person_hit["subject_kind"], "lead_recipient", "{person_hit}");
    assert_eq!(person_hit["subject_ref"], "invoice-recipient");
    assert_eq!(person_hit["owner_name"], "Anna Muster");
    assert_eq!(person_hit["list_logical_id"], "900101");
    let subject = &person_hit["current_subject"];
    assert_eq!(subject["organisation"], false, "{person_hit}");
    assert_eq!(subject["first_name"], "Testomir", "{person_hit}");
    assert_eq!(subject["last_name"], "Korneev", "{person_hit}");
    assert_eq!(subject["residence"], json!(["AT"]), "{person_hit}");
    assert_eq!(subject["relation"], "invoice_recipient", "{person_hit}");
    let notifications: Vec<(String, String)> = sqlx::query_as(
        "SELECT title, COALESCE(body, '') FROM user_notifications WHERE user_id = $1 AND kind = 'sanctions_possible_match'",
    )
    .bind(app.ceo_id)
    .fetch_all(app.pool())
    .await
    .unwrap();
    assert_eq!(notifications.len(), 1);
    for (title, body) in &notifications {
        for name in ["Testomir", "Korneev", "Muster"] {
            assert!(
                !title.contains(name) && !body.contains(name),
                "{title} {body}"
            );
        }
    }
    let (code, body) = qualify(&app, person_lead).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");
    assert!(t16_subjects(&app, person_lead).await.is_empty());
    assert_an_open_hit_changes_nothing(&app, person_lead).await;

    let organisation_lead = insert_lead(
        &app,
        "Ben",
        "Muster",
        Some("1985-03-03"),
        &["DE"],
        json!([]),
    )
    .await;
    set_recipient(
        &app,
        organisation_lead,
        json!({
            "recipient": "third_party",
            "recipient_is_payer": false,
            "recipient_type": "organisation",
            "organisation_name": "Polartek Shipping LLC",
            "country": "CY"
        }),
    )
    .await;
    assert_eq!(
        lead_status(&app, organisation_lead).await["screening"],
        "review_pending"
    );
    let hits = lead_hits(&app, organisation_lead).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    let organisation_hit = hits[0].clone();
    assert_eq!(organisation_hit["subject_kind"], "lead_recipient");
    assert_eq!(organisation_hit["list_entry"]["subject_type"], "entity");
    let subject = &organisation_hit["current_subject"];
    assert_eq!(subject["organisation"], true, "{organisation_hit}");
    assert_eq!(subject["first_name"], "", "{organisation_hit}");
    assert_eq!(
        subject["last_name"], "Polartek Shipping LLC",
        "{organisation_hit}"
    );
    assert_eq!(subject["residence"], json!(["CY"]), "{organisation_hit}");

    decide(
        &app,
        organisation_hit["id"].as_str().unwrap(),
        "confirmed",
        "Same company name and seat as the EU entry",
    )
    .await;
    assert_eq!(
        lead_status(&app, organisation_lead).await["screening"],
        "confirmed"
    );
    let (code, body) = qualify(&app, organisation_lead).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_confirmed");
    let check = enhanced_check(&app, organisation_lead).await;
    assert_eq!(check["required"], true, "{check}");
    assert!(
        check["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|reason| reason == "recipient_sanctioned"),
        "{check}"
    );
    assert_eq!(t16_subjects(&app, organisation_lead).await, vec!["payer"]);
    assert_a_confirmed_hit_is_a_knockout(&app, organisation_lead, "payer", "recipient_sanctioned")
        .await;

    let paying_lead = insert_lead(
        &app,
        "Mia",
        "Muster",
        Some("1992-04-04"),
        &["DE"],
        json!([]),
    )
    .await;
    declare_payer(
        &app,
        paying_lead,
        json!({
            "payer_kind": "third_party",
            "payer_type": "person",
            "first_name": "Testomir",
            "last_name": "Korneev",
            "source_of_funds": "savings"
        }),
    )
    .await;
    set_recipient(
        &app,
        paying_lead,
        json!({
            "recipient": "third_party",
            "recipient_is_payer": true,
            "recipient_type": "person",
            "first_name": "Testomir",
            "last_name": "Korneev",
            "country": "AT"
        }),
    )
    .await;
    assert_eq!(
        lead_status(&app, paying_lead).await["screening"],
        "review_pending"
    );
    let hits = lead_hits(&app, paying_lead).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0]["subject_kind"], "lead_payer", "{hits:?}");
    let recipient_hits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sanctions_hits WHERE lead_id = $1 AND subject_kind = 'lead_recipient'",
    )
    .bind(paying_lead)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(recipient_hits, 0);

    set_recipient(
        &app,
        person_lead,
        json!({
            "recipient": "third_party",
            "recipient_is_payer": false,
            "recipient_type": "person",
            "first_name": "Mia",
            "last_name": "Beispiel",
            "country": "AT"
        }),
    )
    .await;
    assert!(lead_is_queued(&app, person_lead).await);
    lead_status(&app, person_lead).await;
    let still_matches: bool = sqlx::query_scalar(
        "SELECT still_matches FROM sanctions_hits WHERE lead_id = $1 AND subject_kind = 'lead_recipient'",
    )
    .bind(person_lead)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert!(!still_matches);
    sqlx::query("DELETE FROM lead_invoice_recipients WHERE lead_id = $1")
        .bind(person_lead)
        .execute(app.pool())
        .await
        .unwrap();
    assert!(lead_is_queued(&app, person_lead).await);
    decide(
        &app,
        person_hit["id"].as_str().unwrap(),
        "false_positive",
        "Another person: born in Austria, passport checked",
    )
    .await;
    assert_eq!(lead_status(&app, person_lead).await["screening"], "clear");
    assert!(t16_subjects(&app, person_lead).await.is_empty());
}

async fn insert_patient(
    app: &TestApp,
    first_name: &str,
    last_name: &str,
    birth_date: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender,
                                 lifecycle_status, is_active, created_by, languages)
           VALUES ($1, $2, $3, $4::date, 'female', 'active', true, $5, ARRAY['de']::text[])
           RETURNING id"#,
    )
    .bind(format!(
        "P-REL-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    ))
    .bind(first_name)
    .bind(last_name)
    .bind(birth_date)
    .bind(app.pm_id)
    .fetch_one(app.pool())
    .await
    .unwrap()
}

async fn patient_is_queued(app: &TestApp, patient_id: Uuid) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sanctions_screening_queue
                        WHERE subject_type = 'patient' AND subject_id = $1)",
    )
    .bind(patient_id)
    .fetch_one(app.pool())
    .await
    .unwrap()
}

async fn screen_queue(app: &TestApp) {
    gmed_server::sanctions::screening::process_queue(&app.suite.state)
        .await
        .unwrap();
}

async fn patient_hits(app: &TestApp, patient_id: Uuid) -> Vec<Value> {
    open_hits(app)
        .await
        .into_iter()
        .filter(|hit| hit["patient_id"] == json!(patient_id))
        .collect()
}

async fn save_relation(
    app: &TestApp,
    patient_id: Uuid,
    relation_id: Option<&str>,
    body: Value,
) -> Value {
    let (path, expected) = match relation_id {
        Some(relation_id) => (
            format!("/patients/{patient_id}/relations/{relation_id}/update"),
            StatusCode::OK,
        ),
        None => (
            format!("/patients/{patient_id}/relations"),
            StatusCode::CREATED,
        ),
    };
    let (code, saved) = request(app, "POST", &path, &app.ceo(), Some(body)).await;
    assert_eq!(code, expected, "{saved}");
    assert!(!saved.to_string().contains("sanction"), "{saved}");
    saved
}

#[tokio::test]
async fn a_patients_relation_who_pays_is_screened_and_held_like_the_patient() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let patient = insert_patient(&app, "Anna", "Muster", "1990-02-02").await;
    screen_queue(&app).await;
    assert!(patient_hits(&app, patient).await.is_empty());

    let relation = save_relation(
        &app,
        patient,
        None,
        json!({
            "related_name": "Testomir Korneev",
            "relation_type": "friend",
            "is_default_payer": false
        }),
    )
    .await;
    let relation_id = relation["id"].as_str().unwrap().to_string();
    assert!(
        patient_is_queued(&app, patient).await,
        "a new relation queues its patient"
    );
    screen_queue(&app).await;
    assert!(patient_hits(&app, patient).await.is_empty());

    save_relation(
        &app,
        patient,
        Some(&relation_id),
        json!({
            "related_name": "Testomir Korneev",
            "relation_type": "other",
            "email": "zahler@example.com",
            "address_street": "Musterweg 1",
            "address_zip": "10115",
            "address_city": "Berlin",
            "address_country": "DE",
            "is_default_payer": true
        }),
    )
    .await;
    assert!(
        patient_is_queued(&app, patient).await,
        "the payer flag queues the patient"
    );
    screen_queue(&app).await;
    let hits = patient_hits(&app, patient).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    let hit = hits[0].clone();
    assert_eq!(hit["subject_kind"], "patient_relation", "{hit}");
    assert_eq!(hit["subject_ref"], json!(relation_id));
    assert_eq!(hit["lead_id"], Value::Null);
    assert_eq!(hit["owner_name"], "Anna Muster");
    assert_eq!(hit["list_logical_id"], "900101");
    let subject = &hit["current_subject"];
    assert_eq!(subject["organisation"], false, "{hit}");
    assert_eq!(subject["first_name"], "Testomir", "{hit}");
    assert_eq!(subject["last_name"], "Korneev", "{hit}");
    assert_eq!(subject["residence"], json!(["DE"]), "{hit}");
    assert_eq!(subject["relation"], "default_payer", "{hit}");
    let notifications: Vec<(String, String)> = sqlx::query_as(
        "SELECT title, COALESCE(body, '') FROM user_notifications WHERE user_id = $1 AND kind = 'sanctions_possible_match'",
    )
    .bind(app.ceo_id)
    .fetch_all(app.pool())
    .await
    .unwrap();
    assert_eq!(notifications.len(), 1);
    for (title, body) in &notifications {
        for name in ["Testomir", "Korneev", "Muster"] {
            assert!(
                !title.contains(name) && !body.contains(name),
                "{title} {body}"
            );
        }
    }
    let (code, body) = request(
        &app,
        "POST",
        &format!("/patients/{patient}/order-intakes"),
        &app.pm(),
        Some(json!({})),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");
    let (code, relations) = request(
        &app,
        "GET",
        &format!("/patients/{patient}/relations"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{relations}");
    assert!(!relations.to_string().contains("sanction"), "{relations}");

    let other = insert_patient(&app, "Ben", "Muster", "1985-03-03").await;
    save_relation(
        &app,
        other,
        None,
        json!({
            "related_name": "Mia Beispiel",
            "relation_type": "spouse",
            "address_country": "AT",
            "is_default_payer": true
        }),
    )
    .await;
    screen_queue(&app).await;
    assert!(patient_hits(&app, other).await.is_empty());

    let friend = save_relation(
        &app,
        other,
        None,
        json!({
            "related_name": "OOO Polartek Shipping",
            "relation_type": "other"
        }),
    )
    .await;
    screen_queue(&app).await;
    assert!(patient_hits(&app, other).await.is_empty());
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
           VALUES ($1, $2, 'execution', 'active', $3)
           RETURNING id"#,
    )
    .bind(format!(
        "ORD-REL-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    ))
    .bind(other)
    .bind(app.pm_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    screen_queue(&app).await;
    sqlx::query("UPDATE orders SET payer_patient_relation_id = $2 WHERE id = $1")
        .bind(order_id)
        .bind(Uuid::parse_str(friend["id"].as_str().unwrap()).unwrap())
        .execute(app.pool())
        .await
        .unwrap();
    assert!(
        patient_is_queued(&app, other).await,
        "the order's payer queues the patient"
    );
    screen_queue(&app).await;
    let order_hits = patient_hits(&app, other).await;
    assert_eq!(order_hits.len(), 1, "{order_hits:?}");
    assert_eq!(order_hits[0]["subject_kind"], "patient_relation");
    assert_eq!(order_hits[0]["list_entry"]["subject_type"], "entity");
    assert_eq!(order_hits[0]["current_subject"]["organisation"], true);
    assert_eq!(
        order_hits[0]["current_subject"]["relation"],
        "invoice_payer"
    );

    save_relation(
        &app,
        patient,
        Some(&relation_id),
        json!({
            "related_name": "Viktor Zahler",
            "relation_type": "other",
            "address_country": "DE",
            "is_default_payer": true
        }),
    )
    .await;
    assert!(patient_is_queued(&app, patient).await);
    screen_queue(&app).await;
    let still_matches: bool = sqlx::query_scalar(
        "SELECT still_matches FROM sanctions_hits WHERE patient_id = $1 AND subject_kind = 'patient_relation'",
    )
    .bind(patient)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert!(!still_matches);
    assert_eq!(patient_hits(&app, patient).await.len(), 1);

    decide(
        &app,
        hit["id"].as_str().unwrap(),
        "false_positive",
        "Another person: born in Berlin in 1990, passport checked",
    )
    .await;
    let (_, body) = request(
        &app,
        "POST",
        &format!("/patients/{patient}/order-intakes"),
        &app.pm(),
        Some(json!({})),
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");
}

async fn insert_patient_order(app: &TestApp, patient_id: Uuid) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
           VALUES ($1, $2, 'execution', 'active', $3)
           RETURNING id"#,
    )
    .bind(format!(
        "ORD-RC-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    ))
    .bind(patient_id)
    .bind(app.pm_id)
    .fetch_one(app.pool())
    .await
    .unwrap()
}

async fn countersign(app: &TestApp, order_id: Uuid) -> (StatusCode, Value) {
    request(
        app,
        "POST",
        &format!("/orders/{order_id}/commercial-basis"),
        &app.pm(),
        Some(json!({ "signed_agency": true })),
    )
    .await
}

async fn patient_country_block(app: &TestApp, patient_id: Uuid) -> Option<Value> {
    let (code, blocks) = request(app, "GET", "/sanctions/country-blocks", &app.ceo(), None).await;
    assert_eq!(code, StatusCode::OK, "{blocks}");
    blocks["patients"]
        .as_array()
        .unwrap_or_else(|| panic!("no patients: {blocks}"))
        .iter()
        .find(|item| item["patient_id"] == json!(patient_id))
        .cloned()
}

#[tokio::test]
async fn a_paying_relations_blocked_country_holds_until_the_ceo_lifts_it_for_the_patient() {
    let Some(app) = test_app().await else {
        return;
    };
    let patient = insert_patient(&app, "Anna", "Muster", "1990-02-02").await;
    let order_id = insert_patient_order(&app, patient).await;

    save_relation(
        &app,
        patient,
        None,
        json!({ "related_name": "Mia Beispiel", "relation_type": "friend", "address_country": "RU" }),
    )
    .await;
    let (_, body) = countersign(&app, order_id).await;
    assert!(not_a_gate_block(&body), "{body}");
    assert!(patient_country_block(&app, patient).await.is_none());

    let payer = save_relation(
        &app,
        patient,
        None,
        json!({
            "related_name": "Viktor Zahler",
            "relation_type": "other",
            "address_street": "Musterweg 1",
            "address_zip": "10115",
            "address_city": "Moskau",
            "address_country": "RU",
            "is_default_payer": true
        }),
    )
    .await;
    let payer_id = payer["id"].as_str().unwrap().to_string();
    let (code, body) = countersign(&app, order_id).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "blocked_country");
    assert_eq!(body["countries"], json!(["RU"]));
    let (_, body) = request(
        &app,
        "POST",
        &format!("/orders/{order_id}/commercial-basis"),
        &app.pm(),
        Some(json!({ "needs_description": "Check-up" })),
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");
    let (_, body) = request(
        &app,
        "POST",
        &format!("/patients/{patient}/order-intakes"),
        &app.pm(),
        Some(json!({})),
    )
    .await;
    assert!(not_a_gate_block(&body), "{body}");
    let (code, relations) = request(
        &app,
        "GET",
        &format!("/patients/{patient}/relations"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{relations}");
    let text = relations.to_string();
    assert!(
        !text.contains("blocked") && !text.contains("sanction"),
        "{relations}"
    );

    let item = patient_country_block(&app, patient)
        .await
        .expect("the patient is listed");
    assert_eq!(item["flag"], "blocked_country", "{item}");
    assert_eq!(item["blocking"], json!(["RU"]), "{item}");
    assert_eq!(item["name"], "Anna Muster", "{item}");
    assert!(item["patient_number"].is_string(), "{item}");
    let subjects = item["subjects"]
        .as_array()
        .unwrap_or_else(|| panic!("subjects: {item}"));
    assert_eq!(subjects.len(), 1, "{item}");
    assert_eq!(subjects[0]["kind"], "patient_relation", "{item}");
    assert_eq!(subjects[0]["role"], "default_payer", "{item}");
    assert_eq!(subjects[0]["name"], "Viktor Zahler", "{item}");
    assert_eq!(subjects[0]["countries"], json!(["RU"]), "{item}");
    assert_eq!(subjects[0]["organisation"], false, "{item}");
    let (code, _) = request(&app, "GET", "/sanctions/country-blocks", &app.pm(), None).await;
    assert_eq!(code, StatusCode::FORBIDDEN);

    let lift_path = format!("/sanctions/patients/{patient}/country-override");
    let reason = json!({ "reason": "Payer lives in Germany since 2001, checked" });
    let (code, _) = request(&app, "POST", &lift_path, &app.pm(), Some(reason.clone())).await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    let (code, lift) = request(&app, "POST", &lift_path, &app.ceo(), Some(reason)).await;
    assert_eq!(code, StatusCode::CREATED, "{lift}");
    assert_eq!(lift["countries"], json!(["RU"]), "{lift}");
    assert_eq!(lift["patient_id"], json!(patient), "{lift}");
    let item = patient_country_block(&app, patient).await.unwrap();
    assert_eq!(item["flag"], "country_lifted", "{item}");
    assert_eq!(item["lift"]["lifted_by_name"], "Clara Chefin", "{item}");
    let (_, body) = countersign(&app, order_id).await;
    assert!(not_a_gate_block(&body), "{body}");

    let (code, body) = request(
        &app,
        "PUT",
        "/sanctions/settings/blocked-countries",
        &app.ceo(),
        Some(json!({ "countries": ["RU", "BY"] })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    save_relation(
        &app,
        patient,
        Some(&payer_id),
        json!({
            "related_name": "Viktor Zahler",
            "relation_type": "other",
            "address_country": "BY",
            "is_default_payer": true
        }),
    )
    .await;
    let (code, body) = countersign(&app, order_id).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["countries"], json!(["BY"]));
    assert_eq!(
        patient_country_block(&app, patient).await.unwrap()["flag"],
        "blocked_country"
    );

    let child = insert_patient(&app, "Mia", "Muster", "2015-06-01").await;
    let child_order = insert_patient_order(&app, child).await;
    save_relation(
        &app,
        child,
        None,
        json!({ "related_name": "Ben Muster", "relation_type": "parent", "address_country": "RU" }),
    )
    .await;
    let (code, body) = countersign(&app, child_order).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "blocked_country");

    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'sanctions_country_block_lifted' AND entity_type = 'patient' AND entity_id = $1",
    )
    .bind(patient)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(audited, 1);
}

#[tokio::test]
async fn the_organisation_box_screens_a_relation_as_an_organisation() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let patient = insert_patient(&app, "Anna", "Muster", "1990-02-02").await;
    screen_queue(&app).await;

    let relation = save_relation(
        &app,
        patient,
        None,
        json!({
            "related_name": "Polartek Shipping",
            "relation_type": "other",
            "is_default_payer": true,
            "is_organisation": false
        }),
    )
    .await;
    assert_eq!(relation["is_organisation"], false, "{relation}");
    let relation_id = relation["id"].as_str().unwrap().to_string();
    screen_queue(&app).await;
    assert!(patient_hits(&app, patient).await.is_empty());

    let saved = save_relation(
        &app,
        patient,
        Some(&relation_id),
        json!({
            "related_name": "Polartek Shipping",
            "relation_type": "other",
            "is_default_payer": true,
            "is_organisation": true
        }),
    )
    .await;
    assert_eq!(saved["is_organisation"], true, "{saved}");
    assert!(
        patient_is_queued(&app, patient).await,
        "the box queues the patient"
    );
    screen_queue(&app).await;
    let hits = patient_hits(&app, patient).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0]["subject_kind"], "patient_relation");
    assert_eq!(hits[0]["list_entry"]["subject_type"], "entity");
    assert_eq!(hits[0]["current_subject"]["organisation"], true);
    assert_eq!(hits[0]["current_subject"]["last_name"], "Polartek Shipping");

    let kept = save_relation(
        &app,
        patient,
        Some(&relation_id),
        json!({
            "related_name": "Polartek Shipping",
            "relation_type": "other",
            "is_default_payer": true
        }),
    )
    .await;
    assert_eq!(kept["is_organisation"], true, "{kept}");
    let stored: Option<bool> =
        sqlx::query_scalar("SELECT is_organisation FROM patient_relations WHERE id = $1")
            .bind(Uuid::parse_str(&relation_id).unwrap())
            .fetch_one(app.pool())
            .await
            .unwrap();
    assert_eq!(stored, Some(true));

    let other = insert_patient(&app, "Ben", "Muster", "1985-03-03").await;
    for name in ["Beispiel GmbH", "Viktor Zahler"] {
        sqlx::query(
            "INSERT INTO patient_relations (patient_id, related_name, relation_type) VALUES ($1, $2, 'other')",
        )
        .bind(other)
        .bind(name)
        .execute(app.pool())
        .await
        .unwrap();
    }
    let linked = save_relation(
        &app,
        other,
        None,
        json!({
            "related_patient_id": patient,
            "related_name": "Anna Muster",
            "relation_type": "sibling",
            "is_organisation": true
        }),
    )
    .await;
    assert_eq!(linked["is_organisation"], false, "{linked}");
    let (code, relations) = request(
        &app,
        "GET",
        &format!("/patients/{other}/relations"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{relations}");
    let shown = |name: &str| {
        relations
            .as_array()
            .unwrap()
            .iter()
            .find(|relation| relation["related_name"] == name)
            .unwrap_or_else(|| panic!("{name}: {relations}"))["is_organisation"]
            .clone()
    };
    assert_eq!(shown("Beispiel GmbH"), true);
    assert_eq!(shown("Viktor Zahler"), false);
    assert_eq!(shown("Anna Muster"), false);
    let linked_answer: Option<bool> = sqlx::query_scalar(
        "SELECT is_organisation FROM patient_relations WHERE patient_id = $1 AND related_patient_id IS NOT NULL",
    )
    .bind(other)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(linked_answer, None);
}

#[tokio::test]
async fn a_free_text_payer_contact_of_an_order_or_invoice_is_screened() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;

    let patient = insert_patient(&app, "Anna", "Muster", "1990-02-02").await;
    let order_id = insert_patient_order(&app, patient).await;
    screen_queue(&app).await;
    assert!(patient_hits(&app, patient).await.is_empty());
    sqlx::query(
        "UPDATE orders SET payer_contact_name = 'Testomir Korneev', payer_address_country = 'AT' WHERE id = $1",
    )
    .bind(order_id)
    .execute(app.pool())
    .await
    .unwrap();
    assert!(
        patient_is_queued(&app, patient).await,
        "the order's payer contact queues the patient"
    );
    screen_queue(&app).await;
    let hits = patient_hits(&app, patient).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    let hit = hits[0].clone();
    assert_eq!(hit["subject_kind"], "payer_contact", "{hit}");
    assert!(
        hit["subject_ref"]
            .as_str()
            .is_some_and(|reference| reference.starts_with("contact-")),
        "{hit}"
    );
    assert_eq!(hit["lead_id"], Value::Null);
    assert_eq!(hit["owner_name"], "Anna Muster");
    assert_eq!(hit["list_logical_id"], "900101");
    assert_eq!(hit["current_subject"]["first_name"], "Testomir", "{hit}");
    assert_eq!(hit["current_subject"]["last_name"], "Korneev", "{hit}");
    assert_eq!(hit["current_subject"]["relation"], "payer_contact", "{hit}");
    assert_eq!(hit["current_subject"]["residence"], json!(["AT"]), "{hit}");
    let (code, body) = request(
        &app,
        "POST",
        &format!("/patients/{patient}/order-intakes"),
        &app.pm(),
        Some(json!({})),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");
    let (code, order) = request(
        &app,
        "GET",
        &format!("/orders/{order_id}"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{order}");
    assert_eq!(
        order["sanctions_hold"], "sanctions_review_pending",
        "{order}"
    );

    sqlx::query(
        r#"INSERT INTO invoices (order_id, patient_id, invoice_type, status, total_net,
                                 total_vat, total_gross, line_items, portal_visible,
                                 created_by, payer_contact_name, payer_address_country)
           VALUES ($1, $2, 'final', 'draft', 30, 0, 30, '[]', true, $3,
                   'Korneev  Testomir', 'CY')"#,
    )
    .bind(order_id)
    .bind(patient)
    .bind(app.pm_id)
    .execute(app.pool())
    .await
    .unwrap();
    assert!(
        patient_is_queued(&app, patient).await,
        "the invoice's payer contact queues the patient"
    );
    screen_queue(&app).await;
    let hits = patient_hits(&app, patient).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0]["id"], hit["id"]);
    assert_eq!(
        hits[0]["current_subject"]["residence"],
        json!(["AT", "CY"]),
        "{hits:?}"
    );

    decide(
        &app,
        hit["id"].as_str().unwrap(),
        "false_positive",
        "Another person: payer's passport and birth date checked",
    )
    .await;
    let (_, order) = request(
        &app,
        "GET",
        &format!("/orders/{order_id}"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(order["sanctions_hold"], Value::Null, "{order}");
    let (_, body) = countersign(&app, order_id).await;
    assert!(not_a_gate_block(&body), "{body}");
    sqlx::query("UPDATE orders SET payer_address_country = 'RU' WHERE id = $1")
        .bind(order_id)
        .execute(app.pool())
        .await
        .unwrap();
    let (code, body) = countersign(&app, order_id).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "blocked_country");
    assert_eq!(body["countries"], json!(["RU"]));
    let item = patient_country_block(&app, patient)
        .await
        .expect("the patient is listed");
    assert_eq!(item["blocking"], json!(["RU"]), "{item}");

    let lead = insert_lead(&app, "Mia", "Beispiel", Some("1992-04-04"), &[], json!([])).await;
    assert_eq!(lead_status(&app, lead).await["screening"], "clear");
    let (code, order) = request(
        &app,
        "POST",
        "/orders",
        &app.pm(),
        Some(json!({ "source_lead_id": lead })),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{order}");
    let lead_order = Uuid::parse_str(order["id"].as_str().unwrap()).unwrap();
    sqlx::query(
        "UPDATE orders SET payer_contact_name = 'OOO Polartek Shipping', payer_address_country = 'CY' WHERE id = $1",
    )
    .bind(lead_order)
    .execute(app.pool())
    .await
    .unwrap();
    assert!(
        lead_is_queued(&app, lead).await,
        "the order's payer contact queues the lead"
    );
    let status = lead_status(&app, lead).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    let hits = lead_hits(&app, lead).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0]["subject_kind"], "payer_contact");
    assert_eq!(hits[0]["patient_id"], Value::Null);
    assert_eq!(hits[0]["current_subject"]["organisation"], true);
    let (code, body) = qualify(&app, lead).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");

    let paying = insert_lead(&app, "Ben", "Beispiel", Some("1988-08-08"), &[], json!([])).await;
    let (code, order) = request(
        &app,
        "POST",
        "/orders",
        &app.pm(),
        Some(json!({ "source_lead_id": paying })),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{order}");
    let paying_order = Uuid::parse_str(order["id"].as_str().unwrap()).unwrap();
    declare_payer(
        &app,
        paying,
        json!({
            "payer_kind": "third_party",
            "payer_type": "person",
            "first_name": "Testomir",
            "last_name": "Korneev",
            "source_of_funds": "savings"
        }),
    )
    .await;
    let contact: Option<String> =
        sqlx::query_scalar("SELECT payer_contact_name FROM orders WHERE id = $1")
            .bind(paying_order)
            .fetch_one(app.pool())
            .await
            .unwrap();
    assert_eq!(contact.as_deref(), Some("Testomir Korneev"));
    assert_eq!(
        lead_status(&app, paying).await["screening"],
        "review_pending"
    );
    let kinds: Vec<String> = lead_hits(&app, paying)
        .await
        .iter()
        .map(|hit| hit["subject_kind"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(kinds, ["lead_payer"]);
}

async fn set_order_payer(app: &TestApp, order_id: Uuid, payer: Value) -> Value {
    let (code, body) = request(
        app,
        "POST",
        &format!("/orders/{order_id}/payer"),
        &app.ceo(),
        Some(payer),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert!(!body.to_string().contains("sanction"), "{body}");
    body
}

async fn stored_order_answer(app: &TestApp, order_id: Uuid) -> Option<bool> {
    sqlx::query_scalar("SELECT payer_contact_is_organisation FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(app.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn the_payer_dialogs_organisation_box_screens_a_payer_contact() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let patient = insert_patient(&app, "Anna", "Muster", "1990-02-02").await;
    let order_id = insert_patient_order(&app, patient).await;
    screen_queue(&app).await;

    let contact = |organisation: Option<bool>| {
        let mut payer = json!({
            "payer_contact_name": "Polartek Shipping",
            "payer_address_street": "Hafenweg 1",
            "payer_address_zip": "20457",
            "payer_address_city": "Hamburg",
            "payer_address_country": "DE",
            "payer_role": "cost_bearer"
        });
        if let Some(organisation) = organisation {
            payer["payer_contact_is_organisation"] = json!(organisation);
        }
        payer
    };
    let saved = set_order_payer(&app, order_id, contact(Some(false))).await;
    assert_eq!(saved["payer_contact_is_organisation"], false, "{saved}");
    assert_eq!(stored_order_answer(&app, order_id).await, Some(false));
    screen_queue(&app).await;
    assert!(patient_hits(&app, patient).await.is_empty());
    set_order_payer(&app, order_id, contact(None)).await;
    assert_eq!(stored_order_answer(&app, order_id).await, Some(false));
    let (code, group) = request(
        &app,
        "GET",
        &format!("/orders/{order_id}/group"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{group}");
    assert_eq!(group["head"]["payer_contact_is_organisation"], false);

    let saved = set_order_payer(&app, order_id, contact(Some(true))).await;
    assert_eq!(saved["payer_contact_is_organisation"], true, "{saved}");
    assert!(
        patient_is_queued(&app, patient).await,
        "the box queues the patient"
    );
    screen_queue(&app).await;
    let hits = patient_hits(&app, patient).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0]["subject_kind"], "payer_contact");
    assert_eq!(hits[0]["list_entry"]["subject_type"], "entity");
    assert_eq!(hits[0]["current_subject"]["organisation"], true);
    assert_eq!(hits[0]["current_subject"]["last_name"], "Polartek Shipping");

    let other = insert_patient(&app, "Ben", "Muster", "1985-03-03").await;
    let other_order = insert_patient_order(&app, other).await;
    let invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (order_id, patient_id, invoice_type, status, total_net,
                                 total_vat, total_gross, line_items, portal_visible,
                                 created_by, payer_contact_name, payer_address_country)
           VALUES ($1, $2, 'final', 'draft', 30, 0, 30, '[]', true, $3,
                   'Beispiel GmbH', 'DE')
           RETURNING id"#,
    )
    .bind(other_order)
    .bind(other)
    .bind(app.pm_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    let (code, invoice) = request(
        &app,
        "GET",
        &format!("/invoices/{invoice_id}"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{invoice}");
    assert_eq!(
        invoice["payer"]["contact_is_organisation"], true,
        "{invoice}"
    );
    screen_queue(&app).await;
    assert!(patient_hits(&app, other).await.is_empty());
    let (code, invoice) = request(
        &app,
        "POST",
        &format!("/invoices/{invoice_id}/payer"),
        &app.ceo(),
        Some(contact(Some(true))),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{invoice}");
    assert_eq!(
        invoice["payer"]["contact_is_organisation"], true,
        "{invoice}"
    );
    let stored: Option<bool> =
        sqlx::query_scalar("SELECT payer_contact_is_organisation FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_one(app.pool())
            .await
            .unwrap();
    assert_eq!(stored, Some(true));
    screen_queue(&app).await;
    let hits = patient_hits(&app, other).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0]["subject_kind"], "payer_contact");
    assert_eq!(hits[0]["current_subject"]["organisation"], true);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'payer_assigned' AND entity_id = $1 AND (new_value ->> 'payer_contact_is_organisation') = 'true'",
    )
    .bind(invoice_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(audited, 1);
}

#[tokio::test]
async fn a_payer_that_caused_an_open_hit_can_be_corrected_but_the_hold_stays() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let lead = insert_lead(&app, "Nora", "Beispiel", Some("1990-03-03"), &[], json!([])).await;
    let (code, order) = request(
        &app,
        "POST",
        "/orders",
        &app.pm(),
        Some(json!({ "source_lead_id": lead })),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{order}");
    let order_id = Uuid::parse_str(order["id"].as_str().unwrap()).unwrap();
    let payer = |name: &str| {
        json!({
            "payer_contact_name": name,
            "payer_address_country": "CY",
            "payer_role": "cost_bearer"
        })
    };
    set_order_payer(&app, order_id, payer("Testomir Korneev")).await;
    assert_eq!(lead_status(&app, lead).await["screening"], "review_pending");
    let hits = lead_hits(&app, lead).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0]["subject_kind"], "payer_contact");
    let old_hit = hits[0]["id"].as_str().unwrap().to_string();

    let saved = set_order_payer(&app, order_id, payer("Ben Beispiel")).await;
    assert_eq!(saved["payer_contact_name"], "Ben Beispiel", "{saved}");
    assert!(
        lead_is_queued(&app, lead).await,
        "the corrected payer is screened again"
    );
    assert_eq!(lead_status(&app, lead).await["screening"], "review_pending");
    let hits = lead_hits(&app, lead).await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0]["id"], old_hit.as_str());
    let (code, body) = qualify(&app, lead).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");
    let (code, body) = countersign(&app, order_id).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");

    decide(
        &app,
        &old_hit,
        "false_positive",
        "Payer corrected: a different person was meant",
    )
    .await;
    let (_, body) = qualify(&app, lead).await;
    assert!(not_a_gate_block(&body), "{body}");
}

#[tokio::test]
async fn a_paying_patient_records_hit_holds_the_patient_it_pays_for() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let patient = insert_patient(&app, "Anna", "Muster", "1990-02-02").await;
    let payer = insert_patient(&app, "Testomir", "Korneev", "1961-03-14").await;
    screen_queue(&app).await;
    let payer_hits = patient_hits(&app, payer).await;
    assert_eq!(payer_hits.len(), 1, "{payer_hits:?}");
    assert_eq!(payer_hits[0]["subject_kind"], "patient");
    assert!(patient_hits(&app, patient).await.is_empty());
    let intake = |patient_id: Uuid| {
        let app = &app;
        async move {
            request(
                app,
                "POST",
                &format!("/patients/{patient_id}/order-intakes"),
                &app.pm(),
                Some(json!({})),
            )
            .await
        }
    };
    let (_, body) = intake(patient).await;
    assert!(not_a_gate_block(&body), "{body}");

    let order_id = insert_patient_order(&app, patient).await;
    set_order_payer(
        &app,
        order_id,
        json!({ "payer_patient_id": payer, "payer_role": "cost_bearer" }),
    )
    .await;
    let (code, body) = intake(patient).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");
    let (code, body) = countersign(&app, order_id).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");
    assert!(patient_hits(&app, patient).await.is_empty());
    let (code, group) = request(
        &app,
        "GET",
        &format!("/orders/{order_id}/group"),
        &app.ceo(),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{group}");
    assert!(!group.to_string().contains("sanction"), "{group}");

    save_relation(
        &app,
        payer,
        None,
        json!({
            "related_name": "OOO Polartek Shipping",
            "relation_type": "other",
            "is_default_payer": true
        }),
    )
    .await;
    screen_queue(&app).await;
    assert_eq!(patient_hits(&app, payer).await.len(), 2);
    decide(
        &app,
        payer_hits[0]["id"].as_str().unwrap(),
        "false_positive",
        "Another person: payer's passport and birth place checked",
    )
    .await;
    let (_, body) = intake(patient).await;
    assert!(not_a_gate_block(&body), "{body}");
    let (code, body) = intake(payer).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_review_pending");

    sqlx::query("UPDATE patients SET address_country = 'RU' WHERE id = $1")
        .bind(payer)
        .execute(app.pool())
        .await
        .unwrap();
    let (code, body) = countersign(&app, order_id).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "blocked_country");
    assert_eq!(body["countries"], json!(["RU"]));
    let item = patient_country_block(&app, patient)
        .await
        .expect("the patient is listed");
    assert_eq!(item["blocking"], json!(["RU"]), "{item}");
    let (code, lift) = request(
        &app,
        "POST",
        &format!("/sanctions/patients/{patient}/country-override"),
        &app.ceo(),
        Some(json!({ "reason": "Payer lives in Germany since 2001, checked" })),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{lift}");
    assert_eq!(lift["countries"], json!(["RU"]), "{lift}");
    let (_, body) = countersign(&app, order_id).await;
    assert!(not_a_gate_block(&body), "{body}");

    let child = insert_patient(&app, "Mia", "Muster", "2001-06-01").await;
    let second_payer = insert_patient(&app, "Testomir", "Korneev", "1961-03-14").await;
    let child_order = insert_patient_order(&app, child).await;
    screen_queue(&app).await;
    let second_hits = patient_hits(&app, second_payer).await;
    assert_eq!(second_hits.len(), 1, "{second_hits:?}");
    sqlx::query(
        r#"INSERT INTO invoices (order_id, patient_id, invoice_type, status, total_net,
                                 total_vat, total_gross, line_items, portal_visible,
                                 created_by, payer_patient_id)
           VALUES ($1, $2, 'final', 'draft', 30, 0, 30, '[]', true, $3, $4)"#,
    )
    .bind(child_order)
    .bind(child)
    .bind(app.pm_id)
    .bind(second_payer)
    .execute(app.pool())
    .await
    .unwrap();
    decide(
        &app,
        second_hits[0]["id"].as_str().unwrap(),
        "confirmed",
        "Name, birth date and citizenship match",
    )
    .await;
    let (code, body) = intake(child).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "sanctions_confirmed");
    assert_eq!(body["permanent"], true);
    let child_hits: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sanctions_hits WHERE patient_id = $1")
            .bind(child)
            .fetch_one(app.pool())
            .await
            .unwrap();
    assert_eq!(child_hits, 0);
}

#[tokio::test]
async fn a_relations_birth_date_and_citizenships_are_saved_and_queue_the_patient() {
    let Some(app) = test_app().await else {
        return;
    };
    let patient = insert_patient(&app, "Lena", "Gurkensalat", "2015-06-01").await;
    let created = save_relation(
        &app,
        patient,
        None,
        json!({
            "related_name": "Olga Gurkensalat",
            "relation_type": "mother",
            "birth_date": "1984-03-02",
            "citizenships": ["ua", "DE", "UA"]
        }),
    )
    .await;
    assert_eq!(created["birth_date"], "1984-03-02", "{created}");
    assert_eq!(created["citizenships"], json!(["UA", "DE"]), "{created}");
    let relation_id = created["id"].as_str().unwrap().to_string();
    let stored: (Option<chrono::NaiveDate>, Vec<String>) = sqlx::query_as(
        "SELECT birth_date, citizenships FROM patient_relations WHERE id = $1::uuid",
    )
    .bind(&relation_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(
        stored,
        (
            chrono::NaiveDate::from_ymd_opt(1984, 3, 2),
            vec!["UA".to_string(), "DE".to_string()]
        )
    );

    sqlx::query(
        "DELETE FROM sanctions_screening_queue WHERE subject_type = 'patient' AND subject_id = $1",
    )
    .bind(patient)
    .execute(app.pool())
    .await
    .unwrap();
    let kept = save_relation(
        &app,
        patient,
        Some(&relation_id),
        json!({ "related_name": "Olga Gurkensalat", "relation_type": "mother" }),
    )
    .await;
    assert_eq!(kept["birth_date"], "1984-03-02", "{kept}");
    assert_eq!(kept["citizenships"], json!(["UA", "DE"]), "{kept}");
    assert!(
        !patient_is_queued(&app, patient).await,
        "nothing screened changed"
    );

    let changed = save_relation(
        &app,
        patient,
        Some(&relation_id),
        json!({
            "related_name": "Olga Gurkensalat",
            "relation_type": "mother",
            "birth_date": "",
            "citizenships": ["PL"]
        }),
    )
    .await;
    assert_eq!(changed["birth_date"], Value::Null, "{changed}");
    assert_eq!(changed["citizenships"], json!(["PL"]), "{changed}");
    assert!(
        patient_is_queued(&app, patient).await,
        "a changed citizenship queues the patient"
    );

    for body in [
        json!({ "related_name": "Olga Gurkensalat", "relation_type": "mother", "citizenships": ["Polen"] }),
        json!({ "related_name": "Olga Gurkensalat", "relation_type": "mother", "birth_date": "2999-01-01" }),
    ] {
        let (code, _) = request(
            &app,
            "POST",
            &format!("/patients/{patient}/relations/{relation_id}/update"),
            &app.ceo(),
            Some(body),
        )
        .await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
    }
}

#[tokio::test]
async fn a_parent_without_a_billing_role_is_screened_but_raises_no_trigger() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let father = Uuid::new_v4();
    let mother = Uuid::new_v4();
    let minor = insert_lead(
        &app,
        "Mila",
        "Beispiel",
        Some("2016-04-04"),
        &[],
        json!([
            { "id": father, "name": "Testomir Korneev", "relation": "father", "birth_date": "1961-03-14" },
            { "id": mother, "name": "Anna Beispiel", "relation": "mother" }
        ]),
    )
    .await;
    let status = lead_status(&app, minor).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    let hits = open_hits(&app).await;
    let hit = hits
        .iter()
        .find(|hit| hit["subject_kind"] == "lead_guardian")
        .unwrap_or_else(|| panic!("the father is screened: {hits:?}"));
    decide(
        &app,
        hit["id"].as_str().unwrap(),
        "confirmed",
        "Synthetic list entry, same person",
    )
    .await;
    assert!(t16_subjects(&app, minor).await.is_empty());

    let (code, body) = request(
        &app,
        "PUT",
        &format!("/leads/{minor}/representatives/{father}/billing-role"),
        &app.pm(),
        Some(json!({ "receives_invoice": true, "pays": false })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(t16_subjects(&app, minor).await, ["payer"]);
}

#[tokio::test]
async fn a_parents_hit_counts_by_the_role_it_has_now() {
    let Some(app) = test_app().await else {
        return;
    };
    load_synthetic_list(&app).await;
    let father = Uuid::new_v4();
    let mother = Uuid::new_v4();
    let minor = insert_lead(
        &app,
        "Mila",
        "Beispiel",
        Some("2016-04-04"),
        &[],
        json!([
            { "id": father, "name": "Testomir Korneev", "relation": "father", "birth_date": "1961-03-14" },
            { "id": mother, "name": "Anna Beispiel", "relation": "mother" }
        ]),
    )
    .await;
    let set_role = |person: Uuid| {
        let app = &app;
        async move {
            let (code, body) = request(
                app,
                "PUT",
                &format!("/leads/{minor}/representatives/{person}/billing-role"),
                &app.pm(),
                Some(json!({ "receives_invoice": true, "pays": false })),
            )
            .await;
            assert_eq!(code, StatusCode::OK, "{body}");
        }
    };
    set_role(father).await;
    let status = lead_status(&app, minor).await;
    assert_eq!(status["screening"], "review_pending", "{status}");
    let hits = open_hits(&app).await;
    let hit = hits
        .iter()
        .find(|hit| hit["subject_kind"] == "lead_guardian")
        .unwrap_or_else(|| panic!("the father is screened: {hits:?}"));
    assert!(
        hit["subject_snapshot"]["relation"]
            .as_str()
            .is_none_or(|relation| relation.contains("invoice_recipient")),
        "{hit}"
    );
    assert_eq!(t16_subjects(&app, minor).await, ["payer"]);
    decide(
        &app,
        hit["id"].as_str().unwrap(),
        "confirmed",
        "Synthetic list entry, same person",
    )
    .await;
    assert_eq!(t16_subjects(&app, minor).await, ["payer"]);

    set_role(mother).await;
    assert!(t16_subjects(&app, minor).await.is_empty());
}
