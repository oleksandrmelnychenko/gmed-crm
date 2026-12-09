//! Integration tests for the representation of a lead (owner spec
//! "Patientenformular (Lead-Link)", section 3): an adult's representative and
//! legal guardian, the legal representatives of a minor, their files, what
//! "send to the manager" needs of them, and what staff read and change.
//! Synthetic data only.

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
const PDF: &[u8] = b"%PDF-1.4\n% synthetic representative document\n%%EOF\n";

struct TestApp {
    suite: support::TestSuiteContext,
    sales_id: Uuid,
    patient_manager_id: Uuid,
    concierge_id: Uuid,
}

impl TestApp {
    fn staff(&self, role: &str) -> String {
        let user_id = match role {
            "sales" => self.sales_id,
            "patient_manager" => self.patient_manager_id,
            "concierge" => self.concierge_id,
            other => panic!("unexpected role {other}"),
        };
        bearer(user_id, role)
    }
}

fn bearer(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

async fn seed_user(pool: &PgPool, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!(
        "representation-{role}-{}@example.com",
        Uuid::new_v4().simple()
    ))
    .bind(format!("{role} representation"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn test_app() -> Option<TestApp> {
    let suite = support::suite_context(TEST_SECRET).await?;
    let sales_id = seed_user(&suite.pool, "sales").await;
    let patient_manager_id = seed_user(&suite.pool, "patient_manager").await;
    let concierge_id = seed_user(&suite.pool, "concierge").await;
    Some(TestApp {
        suite,
        sales_id,
        patient_manager_id,
        concierge_id,
    })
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

async fn upload_file(
    app: &axum::Router,
    path: &str,
    bearer: &str,
    file_name: &str,
    content_type: &str,
    bytes: &[u8],
) -> (StatusCode, Value) {
    let boundary = format!("----gmed-boundary-{}", Uuid::new_v4().simple());
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method("POST")
        .uri(path)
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

/// A unique e-mail address of the test.
fn address(name: &str) -> String {
    format!("{name}.{}@example.com", Uuid::new_v4().simple())
}

/// An adult lead (Anna Muster) with its patient login and the given trusted
/// contacts; returns (lead, bearer).
async fn adult_lead(app: &TestApp, trusted_contacts: Value) -> (Uuid, String) {
    let (status, created) = json_request(
        &app.suite.app,
        "POST",
        "/api/v1/leads",
        &app.staff("patient_manager"),
        Some(json!({
            "first_name": "Anna",
            "last_name": "Muster",
            "date_of_birth": "1985-03-02",
            "email": address("anna.muster"),
            "trusted_contacts": trusted_contacts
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
    (lead_id, bearer(user_id, "patient"))
}

/// A minor lead (Mia Muster) with the given trusted contacts.
async fn minor_lead(app: &TestApp, trusted_contacts: Value) -> Uuid {
    let (status, created) = json_request(
        &app.suite.app,
        "POST",
        "/api/v1/leads",
        &app.staff("patient_manager"),
        Some(json!({
            "first_name": "Mia",
            "last_name": "Muster",
            "date_of_birth": "2016-04-05",
            "email": address("mia.muster"),
            "trusted_contacts": trusted_contacts
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert!(created["portal_account"].is_null(), "{created}");
    created["id"].as_str().unwrap().parse().unwrap()
}

/// Issues the parents' access for a trusted contact; returns the bearer.
async fn guardian_login(app: &TestApp, lead_id: Uuid, contact_id: Uuid) -> (Uuid, String) {
    let (status, issued) = json_request(
        &app.suite.app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/portal-guardians"),
        &app.staff("patient_manager"),
        Some(json!({ "trusted_contact_id": contact_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let user_id: Uuid = issued["user_id"].as_str().unwrap().parse().unwrap();
    (user_id, bearer(user_id, "patient"))
}

async fn give_inquiry_consent(app: &axum::Router, lead_id: Uuid, bearer: &str) {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("/api/v1/me/lead-requests/{lead_id}/consent"),
        bearer,
        Some(json!({
            "purpose": "lead_inquiry_processing",
            "version": CONSENT_VERSION,
            "language": "de"
        })),
    )
    .await;
    assert!(
        status == StatusCode::CREATED || status == StatusCode::OK,
        "{status} {body}"
    );
}

fn missing(body: &Value) -> Vec<String> {
    body["progress"]["missing_for_submit"]
        .as_array()
        .unwrap_or_else(|| panic!("no missing list: {body}"))
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// The representation keys of the missing list (with the two adult answers)
/// and, once the risk assessment runs, of follow-up block G (an adult's
/// representative or guardian, trigger flow 2026-10-07).
/// The person's own PEP and sanctions answers, as the cabinet sends them
/// (owner 2026-11-03: every representative answers them before the send).
async fn answer_pep(app: &axum::Router, person_path: &str, bearer: &str) {
    let (status, body) = json_request(
        app,
        "POST",
        &format!("{person_path}/country-questions"),
        bearer,
        Some(json!({ "pep_self": false, "pep_related": false, "sanctions_links": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

fn missing_representation(body: &Value) -> Vec<String> {
    let mut keys: Vec<String> = missing(body)
        .into_iter()
        .filter(|key| {
            ["rep1_", "rep2_", "agent_", "guardian_"]
                .iter()
                .any(|prefix| key.starts_with(prefix))
                || key == "has_representative"
                || key == "under_guardianship"
        })
        .collect();
    // Block G asks what the first step still misses once more: each key once.
    if let Some(block) = body["follow_up"]["missing"]["G"].as_array() {
        for key in block.iter().filter_map(Value::as_str) {
            if !keys.iter().any(|known| known == key) {
                keys.push(key.to_string());
            }
        }
    }
    keys
}

/// Starts the risk assessment of the lead (a reviewer's restart): from then
/// on an adult's representative is asked in follow-up block G.
async fn start_assessment(app: &TestApp, lead_id: Uuid) {
    let ceo = bearer(seed_user(&app.suite.pool, "ceo").await, "ceo");
    let (status, body) = json_request(
        &app.suite.app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/risk-assessment/restart"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

fn keys(slot: &str, fields: &[&str]) -> Vec<String> {
    fields
        .iter()
        .map(|field| format!("{slot}_{field}"))
        .collect()
}

// Staff enter the identity document data (trigger flow 2026-10-07).
const ADULT_FIELDS: [&str; 9] = [
    "first_name",
    "last_name",
    "date_of_birth",
    "street",
    "zip",
    "city",
    "country",
    "id_upload",
    "authority_upload",
];

/// The PEP and sanctions answers every representative gives for themselves.
const PEP_FIELDS: [&str; 3] = ["pep_self", "pep_related", "sanctions_links"];

const MINOR_FIELDS: [&str; 6] = [
    "first_name",
    "last_name",
    "email",
    "phone",
    "country",
    "citizenships",
];

fn representative(body: &Value, id: Uuid) -> Value {
    body["representation"]["representatives"]
        .as_array()
        .unwrap_or_else(|| panic!("no representatives: {body}"))
        .iter()
        .find(|person| person["id"] == json!(id))
        .cloned()
        .unwrap_or_else(|| panic!("no representative {id}: {body}"))
}

/// What the form sends for a complete adult representative.
fn complete_adult_person(role: &str) -> Value {
    json!({
        "role": role,
        "first_name": "Ben",
        "last_name": "Muster",
        "date_of_birth": "1984-07-09",
        "street": "Nebenweg 2",
        "zip": "80331",
        "city": "München",
        "country": "de"
    })
}

/// What the form sends for the rest of a complete legal representative of a
/// minor (name and contact apart).
fn complete_parent_details() -> Value {
    json!({
        "date_of_birth": "1985-03-02",
        "birth_place": "Berlin",
        "citizenships": ["de"],
        "street": "Musterweg 1",
        "zip": "10115",
        "city": "Berlin",
        "country": "DE",
        "phone": "+49 30 000000"
    })
}

#[tokio::test]
async fn an_invoice_names_the_chosen_parent_and_never_another_childs_contact() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let mother = Uuid::new_v4();
    let father = Uuid::new_v4();
    let mother_email = address("anna.invoice");
    let father_email = address("ben.invoice");
    let lead = minor_lead(
        &app,
        json!([
            {"id":mother,"name":"Anna Muster","relation":"mother","email":mother_email},
            {"id":father,"name":"Ben Muster","relation":"father","email":father_email}
        ]),
    )
    .await;
    let (_, login) = guardian_login(&app, lead, mother).await;
    let (_, father_login) = guardian_login(&app, lead, father).await;
    give_inquiry_consent(router, lead, &login).await;
    let base = format!("/api/v1/me/lead-requests/{lead}");
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{base}/billing"),
        &login,
        Some(json!({"invoice_recipient":"self"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // "Ich" of the mother's login is the mother (owner 2026-10-21).
    assert!(
        !missing(&body).contains(&"recipient_representative_id".into()),
        "{body}"
    );
    assert_eq!(
        body["billing"]["recipient"]["name"], "Anna Muster",
        "{body}"
    );

    // Choosing the other parent does not expand the short initial form into passport/address questions.
    let (status, short) = json_request(
        router,
        "POST",
        &format!("{base}/billing"),
        &login,
        Some(json!({"recipient_representative_id":father,"recipient_first_name":"Forged"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{short}");
    assert_eq!(short["billing"]["recipient"]["name"], "Ben Muster");
    assert!(!missing(&short).contains(&"recipient_representative_id".into()));
    assert!(!missing(&short).contains(&"rep2_street".into()));
    for (id, actor) in [(mother, &login), (father, &father_login)] {
        let mut details = complete_parent_details();
        details["street"] = json!(if id == father {
            "Vaterweg 2"
        } else {
            "Mutterweg 1"
        });
        let (status, body) = json_request(
            router,
            "POST",
            &format!("{base}/representatives/{id}"),
            actor,
            Some(details),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let mother_payer = json!({"payer_kind":"third_party","payer_type":"person",
        "first_name":"Anna","last_name":"Muster","email":mother_email,
        "date_of_birth":"1985-03-02","country":"DE","citizenships":["DE"],"relationship_kind":"parent"});
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{base}/payer"),
        &login,
        Some(mother_payer),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The mother pays as representative (2026-10-19) and is the Auftraggeber:
    // the invoice follows her, never stays with the father (owner 2026-11-03).
    assert_eq!(body["billing"]["invoice_to"], "other");
    assert_eq!(body["billing"]["invoice_name"], "Anna Muster");
    assert_eq!(
        body["billing"]["recipient"]["representative_id"],
        json!(mother),
        "{body}"
    );
    let (status, _) = json_request(
        router,
        "POST",
        &format!("{base}/billing"),
        &login,
        Some(json!({"invoice_recipient_is_payer":true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = json_request(router, "POST", &format!("{base}/payer"), &login,
        Some(json!({"payer_kind":"third_party","payer_type":"person","first_name":"Ben","last_name":"Muster",
            "email":father_email,"date_of_birth":"1985-03-02","country":"DE","citizenships":["DE"],"relationship_kind":"parent"}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!missing(&body).contains(&"payer_kind".into()), "{body}");
    assert_eq!(
        body["billing"]["payment_route_by"], "payer",
        "The other parent's private questionnaire stays on their own access"
    );
    let (status, delivered) = json_request(
        router,
        "POST",
        &format!("{base}/billing"),
        &login,
        Some(json!({"recipient_email":"invoice-office@example.com"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{delivered}");
    assert_eq!(
        delivered["billing"]["invoice_email"],
        "invoice-office@example.com"
    );
    assert!(
        !missing(&delivered).contains(&"payer_kind".into()),
        "Invoice delivery does not change the payer: {delivered}"
    );

    let (status, saved) = json_request(router, "GET", &base, &login, None).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["billing"]["recipient"]["representative_id"],
        json!(father)
    );
    let foreign = Uuid::new_v4();
    let _other = minor_lead(&app, json!([{ "id":foreign,"name":"Foreign Parent","relation":"mother","email":address("foreign.invoice") }])).await;
    let (status, error) = json_request(
        router,
        "POST",
        &format!("{base}/billing"),
        &login,
        Some(json!({"recipient_representative_id":foreign})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["field"], "recipient_representative_id");
    let (status, changed) = json_request(
        router,
        "POST",
        &format!("{base}/representatives/{father}"),
        &father_login,
        Some(json!({"street":"Vaterweg 3"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["billing"]["invoice_name"], "Ben Muster");
    assert_eq!(changed["billing"]["invoice_street"], "Vaterweg 3");
    let (status, removed) = json_request(
        router,
        "DELETE",
        &format!("/api/v1/leads/{lead}/trusted-contacts/{father}"),
        &app.staff("patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    let (status, after) = json_request(router, "GET", &base, &login, None).await;
    assert_eq!(status, StatusCode::OK, "{after}");
    assert!(after["billing"]["invoice_to"].is_null(), "{after}");
    // The answer went with the parent: the step asks again (QA 2026-10-31, B-7).
    assert!(missing(&after).contains(&"invoice_recipient".into()));
}

async fn audit_contexts(pool: &PgPool, action: &str, lead_id: Uuid) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT context FROM audit_log WHERE action = $1 AND entity_id = $2 ORDER BY id",
    )
    .bind(action)
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn an_adult_names_the_person_who_acts_for_him() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pool = &app.suite.pool;
    let aunt = Uuid::new_v4();
    let (lead_id, patient) = adult_lead(
        &app,
        json!([{ "id": aunt, "name": "Tante Muster", "relation": "aunt" }]),
    )
    .await;
    let request = format!("/api/v1/me/lead-requests/{lead_id}");
    let agent = Uuid::new_v4();
    let agent_path = format!("{request}/representatives/{agent}");

    // Nothing is stated yet: both questions are open, nobody is asked for.
    let (status, body) = json_request(router, "GET", &request, &patient, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["minor"], false, "{body}");
    assert_eq!(
        body["representation"],
        json!({
            "has_representative": null,
            "under_guardianship": null,
            "custody": null,
            "custody_stated": false,
            "document_stage": false,
            "phase": "documents",
            "custody_set_by_staff": false,
            "representatives": [],
        }),
        "{body}"
    );
    // "Does somebody act on your behalf?" first; the court-appointed question
    // follows its "yes" only (owner 2026-10-11).
    assert_eq!(missing_representation(&body), vec!["has_representative"]);

    // A key that does not fit an adult, an unknown key and a value of another
    // type are refused with the key.
    for (refused, field) in [
        (json!({ "custody": "joint" }), "custody"),
        (json!({ "has_login": true }), "has_login"),
        (json!({ "has_representative": "yes" }), "has_representative"),
    ] {
        let (status, error) = json_request(
            router,
            "POST",
            &format!("{request}/representation"),
            &patient,
            Some(refused),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
        assert_eq!(error["code"], "invalid_field", "{error}");
        assert_eq!(error["field"], field, "{error}");
    }
    // Nobody is entered before the question is answered with yes.
    let (status, error) = json_request(
        router,
        "POST",
        &agent_path,
        &patient,
        Some(complete_adult_person("authorised_representative")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["code"], "representation_not_declared", "{error}");

    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &patient,
        Some(json!({ "has_representative": true, "under_guardianship": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["representation"]["has_representative"], true);
    assert_eq!(body["representation"]["under_guardianship"], false);
    // The base form asks for the whole person but staff's identity data
    // (owner 2026-10-07: identified before sending).
    assert_eq!(
        missing_representation(&body),
        keys("agent", &ADULT_FIELDS),
        "{body}"
    );
    start_assessment(&app, lead_id).await;
    let (_, preview) = json_request(router, "GET", &request, &patient, None).await;
    assert_eq!(preview["follow_up"]["before_submit"], false, "{preview}");
    assert_eq!(preview["follow_up"]["blocks"], json!([]), "{preview}");
    assert_eq!(
        missing_representation(&preview),
        keys("agent", &ADULT_FIELDS),
        "the base form still asks for the representative: {preview}"
    );
    // From here the fixture represents an already submitted base form.
    // Staff follow-up then exposes G/I without duplicating them beforehand.
    sqlx::query("UPDATE leads SET portal_submitted_at = clock_timestamp() WHERE id = $1")
        .bind(lead_id)
        .execute(&app.suite.pool)
        .await
        .unwrap();
    let (_, body) = json_request(router, "GET", &request, &patient, None).await;
    assert_eq!(body["follow_up"]["blocks"], json!(["G", "I"]), "{body}");
    assert_eq!(
        missing_representation(&body),
        keys("agent", &ADULT_FIELDS),
        "{body}"
    );

    // The role is needed, fits an adult, and a person has a last name.
    for (refused, code) in [
        (
            json!({ "last_name": "Muster" }),
            "representative_role_invalid",
        ),
        (
            json!({ "role": "legal_representative", "last_name": "Muster" }),
            "representative_role_invalid",
        ),
        (
            json!({ "role": "authorised_representative", "first_name": "Ben" }),
            "invalid_field",
        ),
        (
            json!({ "role": "authorised_representative", "last_name": "Muster", "mine": true }),
            "invalid_field",
        ),
    ] {
        let (status, error) =
            json_request(router, "POST", &agent_path, &patient, Some(refused)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
        assert_eq!(error["code"], code, "{error}");
    }
    // The legal guardian is not asked for: the lead is not under guardianship.
    let (status, error) = json_request(
        router,
        "POST",
        &agent_path,
        &patient,
        Some(complete_adult_person("legal_guardian")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["code"], "representation_not_declared", "{error}");
    // The id of another trusted contact cannot become the representative.
    let (status, error) = json_request(
        router,
        "POST",
        &format!("{request}/representatives/{aunt}"),
        &patient,
        Some(complete_adult_person("authorised_representative")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["code"], "representative_id_taken", "{error}");

    // The first save with the last name creates the person.
    let (status, body) = json_request(
        router,
        "POST",
        &agent_path,
        &patient,
        Some(json!({ "role": "authorised_representative", "last_name": " Muster " })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let person = representative(&body, agent);
    assert_eq!(person["slot"], "agent", "{person}");
    assert_eq!(person["role"], "authorised_representative", "{person}");
    assert_eq!(person["relation"], "representative", "{person}");
    assert_eq!(person["first_name"], "", "{person}");
    assert_eq!(person["last_name"], "Muster", "{person}");
    assert_eq!(person["mine"], false, "{person}");
    assert_eq!(person["email_locked"], false, "{person}");
    assert_eq!(person["can_remove"], true, "{person}");
    assert_eq!(person["citizenships"], json!([]), "{person}");
    assert_eq!(person["identity_documents"], json!([]), "{person}");
    assert_eq!(person["authority_documents"], json!([]), "{person}");
    // Nobody else can be entered for the same question.
    let (status, error) = json_request(
        router,
        "POST",
        &format!("{request}/representatives/{}", Uuid::new_v4()),
        &patient,
        Some(complete_adult_person("authorised_representative")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["code"], "representative_limit", "{error}");

    // Values are validated like the lead's own; a refused save stores nothing.
    for (refused, code, field) in [
        (
            json!({ "date_of_birth": "2012-01-01" }),
            "invalid_field",
            "date_of_birth",
        ),
        (json!({ "country": "Germany" }), "invalid_field", "country"),
        // The data of the own document may be typed here (owner
        // 2026-11-10); an expired document has its own code.
        (
            json!({ "id_valid_until": "2020-01-01" }),
            "id_document_expired",
            "id_valid_until",
        ),
        (
            json!({ "role": "legal_guardian" }),
            "representative_role_invalid",
            "role",
        ),
        (json!({ "last_name": "" }), "invalid_field", "last_name"),
    ] {
        let (status, error) =
            json_request(router, "POST", &agent_path, &patient, Some(refused)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
        assert_eq!(error["code"], code, "{error}");
        assert_eq!(error["field"], field, "{error}");
    }
    let (status, body) = json_request(
        router,
        "POST",
        &agent_path,
        &patient,
        Some(complete_adult_person("authorised_representative")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let person = representative(&body, agent);
    assert_eq!(person["first_name"], "Ben", "{person}");
    assert_eq!(person["date_of_birth"], "1984-07-09", "{person}");
    assert_eq!(person["country"], "DE", "{person}");
    assert!(person["id_valid_until"].is_null(), "{person}");
    assert_eq!(
        missing_representation(&body),
        vec![
            "agent_id_upload",
            "agent_authority_upload",
            "agent_pep_self",
            "agent_pep_related",
            "agent_sanctions_links",
        ],
        "{body}"
    );
    answer_pep(router, &agent_path, &patient).await;

    // The data of the representative's identity document, typed in the
    // cabinet (owner 2026-11-10): stored as typed and marked for staff.
    let (status, body) = json_request(
        router,
        "POST",
        &agent_path,
        &patient,
        Some(json!({ "id_document_type": "passport", "id_document_number": " l898902c3 ", "id_valid_until": "2099-01-01" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let person = representative(&body, agent);
    assert_eq!(person["id_document_type"], "passport", "{person}");
    assert_eq!(person["id_valid_until"], "2099-01-01", "{person}");
    assert_eq!(person["id_data_by_staff"], false, "{person}");
    let (_, intake) = json_request(
        router,
        "GET",
        &format!("/api/v1/leads/{lead_id}/portal-intake"),
        &app.staff("patient_manager"),
        None,
    )
    .await;
    let seen = representative(&intake, agent);
    assert_eq!(seen["id_data_typed_by_client"], true, "{seen}");
    assert!(seen["id_data_entered_at"].is_null(), "{seen}");
    // Once staff saved the data in the wizard they are staff's: the cabinet
    // reads them and no longer changes them.
    sqlx::query("UPDATE lead_representatives SET id_data_entered_at = now() WHERE lead_id = $1 AND contact_id = $2")
        .bind(lead_id)
        .bind(agent)
        .execute(pool)
        .await
        .unwrap();
    let (status, error) = json_request(
        router,
        "POST",
        &agent_path,
        &patient,
        Some(json!({ "id_document_number": "X1234567" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["code"], "staff_only", "{error}");
    assert_eq!(error["field"], "id_document_number", "{error}");
    // The other fields of the person still save.
    let (status, body) = json_request(
        router,
        "POST",
        &agent_path,
        &patient,
        Some(complete_adult_person("authorised_representative")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        representative(&body, agent)["id_data_by_staff"],
        true,
        "{body}"
    );
    let (_, intake) = json_request(
        router,
        "GET",
        &format!("/api/v1/leads/{lead_id}/portal-intake"),
        &app.staff("patient_manager"),
        None,
    )
    .await;
    assert_eq!(
        representative(&intake, agent)["id_data_typed_by_client"],
        false,
        "{intake}"
    );
    // Staff filling in the client's form change them as in the wizard, and
    // the save is staff's, with the name (QA 2026-11-13: stored without one).
    sqlx::query("UPDATE lead_representatives SET id_data_entered_at = NULL, id_data_entered_by = NULL WHERE lead_id = $1 AND contact_id = $2")
        .bind(lead_id)
        .bind(agent)
        .execute(pool)
        .await
        .unwrap();
    let (status, body) = json_request(
        router,
        "POST",
        &agent_path,
        &app.staff("patient_manager"),
        Some(json!({ "id_document_number": "X7654321" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (number, entered_by, entered_at): (
        Option<String>,
        Option<Uuid>,
        Option<chrono::DateTime<chrono::Utc>>,
    ) = sqlx::query_as(
        "SELECT id_document_number, id_data_entered_by, id_data_entered_at FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2",
    )
    .bind(lead_id)
    .bind(agent)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(number.as_deref(), Some("X7654321"));
    assert_eq!(entered_by, Some(app.patient_manager_id));
    assert!(entered_at.is_some());
    let (status, body) = json_request(
        router,
        "POST",
        &agent_path,
        &app.staff("patient_manager"),
        Some(json!({ "id_document_number": "X7654322" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "staff keep editing: {body}");
    // The client still cannot change staff's entry.
    let (status, error) = json_request(
        router,
        "POST",
        &agent_path,
        &patient,
        Some(json!({ "id_document_number": "X1234567" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["code"], "staff_only", "{error}");
    // The rest of the walk runs without document data, as before.
    sqlx::query(
        "UPDATE lead_representatives SET id_document_type = NULL, id_document_number = NULL, \
         id_valid_until = NULL, id_data_entered_at = NULL, id_data_client_at = NULL \
         WHERE lead_id = $1 AND contact_id = $2",
    )
    .bind(lead_id)
    .bind(agent)
    .execute(pool)
    .await
    .unwrap();

    // The person is a trusted contact of the lead (the keys the wizard
    // writes) with a row for the rest; the aunt is untouched.
    let (contacts, legacy_name): (Value, Option<String>) =
        sqlx::query_as("SELECT trusted_contacts, trusted_contact_name FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(contacts.as_array().unwrap().len(), 2, "{contacts}");
    assert_eq!(contacts[0]["id"], json!(aunt), "{contacts}");
    assert_eq!(
        contacts[1],
        json!({
            "id": agent,
            "related_patient_id": null,
            "name": "Ben Muster",
            "email": null,
            "phone": null,
            "relation": "representative",
            "birth_date": "1984-07-09",
            "address": "Nebenweg 2, 80331 München, Deutschland",
        }),
        "{contacts}"
    );
    assert_eq!(legacy_name.as_deref(), Some("Tante Muster"));
    let (role, origin, city, updated_by_patient): (String, String, Option<String>, bool) =
        sqlx::query_as(
            r#"SELECT role, contact_origin, city, updated_by IS NOT NULL
               FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2"#,
        )
        .bind(lead_id)
        .bind(agent)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(
        (role.as_str(), origin.as_str(), city.as_deref()),
        ("authorised_representative", "portal", Some("München"))
    );
    assert!(updated_by_patient);

    // The audit events name the changed fields, never what was entered.
    // Staff saves through the client's form are audited too (access_kind "staff"); the client's own:
    let events: Vec<Value> = audit_contexts(pool, "lead_portal_update_representative", lead_id)
        .await
        .into_iter()
        .filter(|event| event["access_kind"] == "self")
        .collect();
    assert_eq!(events.len(), 3, "{events:?}");
    // The data of the identity document typed in the cabinet (above).
    assert_eq!(
        events[2]["fields"],
        json!(["id_document_type", "id_document_number", "id_valid_until"]),
        "{events:?}"
    );
    assert_eq!(events[0]["created"], true, "{events:?}");
    assert_eq!(events[0]["fields"], json!(["last_name"]), "{events:?}");
    assert_eq!(events[1]["created"], false, "{events:?}");
    assert!(
        events[1]["fields"]
            .as_array()
            .unwrap()
            .contains(&json!("street")),
        "{events:?}"
    );
    let logged = serde_json::to_string(&events).unwrap();
    for value in ["Muster", "C01X00T47", "Nebenweg", "München"] {
        assert!(!logged.contains(value), "{value} in {logged}");
    }
    assert_eq!(
        audit_contexts(pool, "lead_portal_update_representation", lead_id)
            .await
            .last()
            .map(|event| event["fields"].clone()),
        Some(json!(["has_representative", "under_guardianship"]))
    );

    // The files need the request consent, like the lead's own identity
    // document, and a person who is a representative of this request.
    let identity_upload = format!("{agent_path}/identity-document");
    let authority_upload = format!("{agent_path}/authority-document");
    let (status, error) = upload_file(
        router,
        &identity_upload,
        &patient,
        "ausweis.pdf",
        "application/pdf",
        PDF,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{error}");
    assert_eq!(error["code"], "inquiry_consent_required", "{error}");
    give_inquiry_consent(router, lead_id, &patient).await;
    for stranger in [aunt, Uuid::new_v4()] {
        let (status, error) = upload_file(
            router,
            &format!("{request}/representatives/{stranger}/identity-document"),
            &patient,
            "ausweis.pdf",
            "application/pdf",
            PDF,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{error}");
    }
    let (status, error) = upload_file(
        router,
        &authority_upload,
        &patient,
        "vollmacht.txt",
        "text/plain",
        b"Vollmacht",
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    let (status, body) = upload_file(
        router,
        &identity_upload,
        &patient,
        "ausweis.pdf",
        "application/pdf",
        PDF,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = upload_file(
        router,
        &authority_upload,
        &patient,
        "vollmacht.pdf",
        "application/pdf",
        PDF,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let person = representative(&body, agent);
    let identity_file = &person["identity_documents"][0];
    assert_eq!(identity_file["file_name"], "ausweis.pdf", "{person}");
    assert_eq!(identity_file["uploaded_by_me"], true, "{person}");
    assert_eq!(identity_file["can_delete"], true, "{person}");
    assert_eq!(
        person["authority_documents"][0]["file_name"], "vollmacht.pdf",
        "{person}"
    );
    assert_eq!(
        missing_representation(&body),
        Vec::<String>::new(),
        "{body}"
    );

    // A representative's scan is never the lead's own identity document: the
    // lead's list stays empty, the lead's scan is still missing, the document
    // has a type of its own and cannot be confirmed as an identity document.
    assert_eq!(body["identity_documents"], json!([]), "{body}");
    assert_eq!(body["documents"], json!([]), "{body}");
    assert!(
        missing(&body).contains(&"id_document_upload".to_string()),
        "{body}"
    );
    let identity_document: Uuid = identity_file["id"].as_str().unwrap().parse().unwrap();
    // Kind, document type, category, medical, access category and person.
    let files: Value = sqlx::query_scalar(
        r#"SELECT jsonb_agg(
                      jsonb_build_array(u.kind, d.art, d.category, d.is_medical,
                                        d.access_category, u.representative_id)
                      ORDER BY u.created_at)
           FROM lead_portal_uploads u JOIN documents d ON d.id = u.document_id
           WHERE u.lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        files,
        json!([
            [
                "representative_identity",
                "representative_identity",
                "identity",
                false,
                "internal",
                agent
            ],
            [
                "representative_authority",
                "representative_authority",
                "administrative",
                false,
                "internal",
                agent
            ],
        ])
    );
    let (auto_name, lead_identity_on_file): (String, bool) = sqlx::query_as(
        r#"SELECT d.auto_name,
                  EXISTS (
                      SELECT 1 FROM documents own
                      WHERE own.lead_id = d.lead_id
                        AND own.file_deleted_at IS NULL
                        AND (own.compliance_kind = 'identity'
                             OR lower(own.art) IN ('identity', 'passport', 'passport_scan', 'reisepass'))
                  )
           FROM documents d WHERE d.id = $1"#,
    )
    .bind(identity_document)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(auto_name, "Ausweisdokument – Ben Muster");
    assert!(!lead_identity_on_file);
    let (status, refused) = json_request(
        router,
        "POST",
        &format!("/api/v1/documents/{identity_document}/mark-signed"),
        &app.staff("patient_manager"),
        Some(json!({ "compliance_kind": "identity" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // Staff read the representation with the lead's statements; the
    // concierge, who sees only the service side of a lead, gets none of it.
    let (status, intake) = json_request(
        router,
        "GET",
        &format!("/api/v1/leads/{lead_id}/portal-intake"),
        &app.staff("sales"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    assert!(intake["representation_updated_at"].is_string(), "{intake}");
    assert_eq!(intake["representation"]["has_representative"], true);
    assert_eq!(intake["representation"]["custody"], Value::Null);
    let staff_person = &intake["representation"]["representatives"][0];
    assert_eq!(staff_person["id"], json!(agent), "{intake}");
    assert_eq!(staff_person["slot"], "agent", "{intake}");
    assert_eq!(staff_person["has_login"], false, "{intake}");
    assert_eq!(staff_person["has_data"], true, "{intake}");
    assert_eq!(staff_person["contact_origin"], "portal", "{intake}");
    assert_eq!(staff_person["city"], "München", "{intake}");
    assert!(staff_person.get("mine").is_none(), "{intake}");
    assert!(staff_person.get("can_remove").is_none(), "{intake}");
    assert_eq!(
        staff_person["identity_documents"][0],
        json!({
            "id": identity_document,
            "file_name": "ausweis.pdf",
            "mime_type": "application/pdf",
            "uploaded_at": staff_person["identity_documents"][0]["uploaded_at"],
            "uploaded_by_staff": false,
            "reviewed": false,
        }),
        "{intake}"
    );
    assert_eq!(
        staff_person["authority_documents"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "{intake}"
    );
    // The representative's files are not the lead's identity document, and
    // "N documents" counts the medical files only, as the leads list does (QA
    // 2026-10-11 A-11: one definition, "medical documents" in the UI).
    assert_eq!(intake["identity_documents"], json!([]), "{intake}");
    assert_eq!(intake["progress"]["documents"], 0, "{intake}");
    let (status, intake) = json_request(
        router,
        "GET",
        &format!("/api/v1/leads/{lead_id}/portal-intake"),
        &app.staff("concierge"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    assert!(intake["representation"].is_null(), "{intake}");
    assert!(intake["representation_updated_at"].is_null(), "{intake}");

    // The custody is a minor's; staff do not state it for an adult.
    let (status, error) = json_request(
        router,
        "POST",
        &format!("/api/v1/leads/{lead_id}/representation"),
        &app.staff("patient_manager"),
        Some(json!({ "custody": "joint" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["code"], "custody_minor_only", "{error}");

    // Staff took the copy over: the answer may change, but the protected
    // representative and their document stay on file.
    let (status, reviewed) = json_request(
        router,
        "POST",
        &format!("/api/v1/leads/{lead_id}/portal-intake/documents/{identity_document}/review"),
        &app.staff("patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reviewed}");
    let (_, body) = json_request(router, "GET", &request, &patient, None).await;
    assert_eq!(representative(&body, agent)["can_remove"], false, "{body}");
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &patient,
        Some(json!({ "has_representative": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, error) = json_request(router, "DELETE", &agent_path, &patient, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["code"], "representative_in_use", "{error}");
    let (_, body) = json_request(router, "GET", &request, &patient, None).await;
    assert_eq!(
        body["representation"]["has_representative"], false,
        "{body}"
    );
    assert_eq!(representative(&body, agent)["last_name"], "Muster");
}

#[tokio::test]
async fn an_adult_under_guardianship_names_the_guardian_and_a_no_removes_the_person() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pool = &app.suite.pool;
    let (lead_id, patient) = adult_lead(&app, json!([])).await;
    let request = format!("/api/v1/me/lead-requests/{lead_id}");
    let guardian = Uuid::new_v4();
    let guardian_path = format!("{request}/representatives/{guardian}");

    // Somebody acts for the lead, and that is a court-appointed legal guardian
    // (owner 2026-10-11: the second question follows the "yes").
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &patient,
        Some(json!({ "has_representative": true, "under_guardianship": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    start_assessment(&app, lead_id).await;
    let (_, body) = json_request(router, "GET", &request, &patient, None).await;
    // Asked in the first step and, once the assessment runs, in block G.
    assert_eq!(
        missing_representation(&body),
        keys("guardian", &ADULT_FIELDS),
        "{body}"
    );
    // The representative is not asked for.
    let (status, error) = json_request(
        router,
        "POST",
        &guardian_path,
        &patient,
        Some(complete_adult_person("authorised_representative")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["code"], "representation_not_declared", "{error}");

    let mut betreuer = complete_adult_person("legal_guardian");
    betreuer["first_name"] = json!("Carla");
    betreuer["email"] = json!("Carla.Muster@Example.com");
    betreuer["phone"] = json!("+49 89 000000");
    betreuer["birth_place"] = json!("München");
    betreuer["citizenships"] = json!(["de", "AT", "DE"]);
    let (status, body) =
        json_request(router, "POST", &guardian_path, &patient, Some(betreuer)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let person = representative(&body, guardian);
    assert_eq!(person["slot"], "guardian", "{person}");
    assert_eq!(person["role"], "legal_guardian", "{person}");
    assert_eq!(person["relation"], "guardian", "{person}");
    assert_eq!(person["email"], "carla.muster@example.com", "{person}");
    assert_eq!(person["citizenships"], json!(["DE", "AT"]), "{person}");
    assert_eq!(person["can_remove"], true, "{person}");
    assert_eq!(
        missing_representation(&body),
        vec![
            "guardian_id_upload",
            "guardian_authority_upload",
            "guardian_pep_self",
            "guardian_pep_related",
            "guardian_sanctions_links",
        ],
        "{body}"
    );
    answer_pep(router, &guardian_path, &patient).await;
    // A save that changes nothing answers with the request and writes nothing.
    let saves = audit_contexts(pool, "lead_portal_update_representative", lead_id)
        .await
        .len();
    let (status, body) = json_request(
        router,
        "POST",
        &guardian_path,
        &patient,
        Some(json!({ "first_name": "Carla", "role": "legal_guardian" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        audit_contexts(pool, "lead_portal_update_representative", lead_id)
            .await
            .len(),
        saves
    );

    // The appointment deed and the copy of the identity document.
    give_inquiry_consent(router, lead_id, &patient).await;
    let mut uploaded = Vec::new();
    for part in ["identity-document", "authority-document"] {
        let (status, body) = upload_file(
            router,
            &format!("{guardian_path}/{part}"),
            &patient,
            "betreuer.pdf",
            "application/pdf",
            PDF,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{part}: {body}");
        let person = representative(&body, guardian);
        for list in ["identity_documents", "authority_documents"] {
            for file in person[list].as_array().unwrap() {
                let id: Uuid = file["id"].as_str().unwrap().parse().unwrap();
                if !uploaded.contains(&id) {
                    uploaded.push(id);
                }
            }
        }
    }
    assert_eq!(uploaded.len(), 2);

    // A file is withdrawn like any upload of the request.
    let (status, body) = json_request(
        router,
        "DELETE",
        &format!("{request}/documents/{}", uploaded[1]),
        &patient,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        representative(&body, guardian)["authority_documents"],
        json!([]),
        "{body}"
    );
    assert_eq!(
        missing_representation(&body),
        vec!["guardian_authority_upload"],
        "{body}"
    );

    // "Nobody acts for me" after all: the court-appointed answer goes with
    // it, and the person with the row, the trusted contact and the remaining
    // file.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &patient,
        Some(json!({ "has_representative": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["representation"]["has_representative"], false);
    assert!(
        body["representation"]["under_guardianship"].is_null(),
        "{body}"
    );
    assert_eq!(body["representation"]["representatives"], json!([]));
    assert_eq!(missing_representation(&body), Vec::<String>::new());
    let (contacts, rows, registered, stored): (Value, i64, i64, i64) = sqlx::query_as(
        r#"SELECT trusted_contacts,
                  (SELECT count(*) FROM lead_representatives WHERE lead_id = $1),
                  (SELECT count(*) FROM lead_portal_uploads WHERE lead_id = $1),
                  (SELECT count(*) FROM documents
                   WHERE id = ANY($2) AND (storage_key IS NOT NULL OR file_deleted_at IS NULL))
           FROM leads WHERE id = $1"#,
    )
    .bind(lead_id)
    .bind(&uploaded)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(contacts, json!([]));
    assert_eq!((rows, registered, stored), (0, 0, 0));
    let removals = audit_contexts(pool, "lead_portal_remove_representative", lead_id).await;
    assert_eq!(removals.len(), 1, "{removals:?}");
    assert_eq!(removals[0]["representative_id"], json!(guardian));
    assert_eq!(removals[0]["documents_withdrawn"], 1, "{removals:?}");
    // "Yes" again: the court-appointed question is open again.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &patient,
        Some(json!({ "has_representative": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        missing_representation(&body),
        vec!["under_guardianship"],
        "{body}"
    );
    // A court-appointed "yes" without the first "yes" is not kept.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &patient,
        Some(json!({ "has_representative": false, "under_guardianship": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["representation"]["under_guardianship"].is_null(),
        "{body}"
    );
    assert_eq!(missing_representation(&body), Vec::<String>::new());
}

/// Owner decision 2026-10-23: the address of a second parent staff entered
/// decides the automatic link of an existing login, so the other parent's
/// cabinet cannot change it while that parent has no login.
#[tokio::test]
async fn a_parent_cannot_change_the_address_staff_entered_for_the_other_parent() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let mother = Uuid::new_v4();
    let father = Uuid::new_v4();
    let father_email = address("ben.staff");
    let lead_id = minor_lead(
        &app,
        json!([
            { "id": mother, "name": "Anna Muster", "relation": "mother",
              "email": address("anna.staff") },
            { "id": father, "name": "Ben Muster", "relation": "father",
              "email": father_email }
        ]),
    )
    .await;
    let (_, parent) = guardian_login(&app, lead_id, mother).await;
    let request = format!("/api/v1/me/lead-requests/{lead_id}");
    let father_path = format!("{request}/representatives/{father}");

    let (status, body) = json_request(router, "GET", &request, &parent, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mine = representative(&body, mother);
    assert_eq!(mine["email_locked"], true, "{mine}");
    assert_eq!(mine["email_locked_reason"], "login", "{mine}");
    let other = representative(&body, father);
    assert_eq!(other["email_locked"], true, "{other}");
    assert_eq!(other["email_locked_reason"], "staff", "{other}");

    let (status, error) = json_request(
        router,
        "POST",
        &father_path,
        &parent,
        Some(json!({ "email": address("someone.else") })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["code"], "representative_email_staff", "{error}");
    assert_eq!(error["field"], "email", "{error}");
    let (status, error) = json_request(
        router,
        "POST",
        &father_path,
        &parent,
        Some(json!({ "email": null })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["code"], "representative_email_staff", "{error}");

    // The same address and the other fields still save.
    let (status, body) = json_request(
        router,
        "POST",
        &father_path,
        &parent,
        Some(json!({ "email": father_email, "city": "Berlin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(representative(&body, father)["email"], json!(father_email));
}

/// Owner 2026-10-24: staff correct a parent's address and birth data (what
/// the GwG sheet prints). Only what staff changed since loading is written,
/// so a cabinet change made meanwhile stays; the cabinet's rules apply; the
/// change is audited and the contact's one-line address follows.
#[tokio::test]
async fn staff_correct_a_parents_details_without_overwriting_the_cabinet() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let mother = Uuid::new_v4();
    let lead_id = minor_lead(
        &app,
        json!([{ "id": mother, "name": "Anna Muster", "relation": "mother",
                 "email": address("anna.details") }]),
    )
    .await;
    let (_, parent) = guardian_login(&app, lead_id, mother).await;
    let mother_path = format!("/api/v1/me/lead-requests/{lead_id}/representatives/{mother}");
    let (status, body) = json_request(
        router,
        "POST",
        &mother_path,
        &parent,
        Some(
            json!({ "street": "Musterweg 1", "zip": "10115", "city": "Berlin",
                     "country": "DE", "birth_place": "Kyiv" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let staff_path = format!("/api/v1/leads/{lead_id}/representatives/{mother}/details");
    let staff = app.staff("patient_manager");

    // Staff correct the street; the city is left as loaded.
    let (status, body) = json_request(
        router,
        "PUT",
        &staff_path,
        &staff,
        Some(json!({
            "values": { "street": "Neue Str. 5", "city": "Berlin" },
            "base": { "street": "Musterweg 1", "city": "Berlin" },
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let person = representative(&body, mother);
    assert_eq!(person["street"], "Neue Str. 5", "{person}");
    assert_eq!(person["birth_place"], "Kyiv", "{person}");

    // The parent moves meanwhile; a staff save from the older load keeps it.
    let (status, body) = json_request(
        router,
        "POST",
        &mother_path,
        &parent,
        Some(json!({ "city": "Potsdam", "zip": "14467" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        router,
        "PUT",
        &staff_path,
        &staff,
        Some(json!({
            "values": { "city": "Berlin", "zip": "10115", "birth_place": "Lviv" },
            "base": { "city": "Berlin", "zip": "10115", "birth_place": "Kyiv" },
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let person = representative(&body, mother);
    assert_eq!(person["city"], "Potsdam", "{person}");
    assert_eq!(person["zip"], "14467", "{person}");
    assert_eq!(person["birth_place"], "Lviv", "{person}");

    // The contact's one-line address follows the parts.
    let contacts: Value = sqlx::query_scalar("SELECT trusted_contacts FROM leads WHERE id = $1")
        .bind(lead_id)
        .fetch_one(&app.suite.pool)
        .await
        .unwrap();
    let entry = contacts
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == json!(mother))
        .cloned()
        .unwrap();
    assert_eq!(
        entry["address"], "Neue Str. 5, 14467 Potsdam, Deutschland",
        "{entry}"
    );

    // The cabinet's rules; the contacts are not changed here.
    let (status, error) = json_request(
        router,
        "PUT",
        &staff_path,
        &staff,
        Some(json!({ "values": { "country": "XX" }, "base": { "country": "DE" } })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["field"], "country", "{error}");
    let (status, error) = json_request(
        router,
        "PUT",
        &staff_path,
        &staff,
        Some(json!({ "values": { "email": "eve@example.com" } })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");

    // Staff only; audited once per write.
    let (status, _) = json_request(
        router,
        "PUT",
        &staff_path,
        &parent,
        Some(json!({ "values": { "street": "X" } })),
    )
    .await;
    assert!(
        status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED,
        "{status}"
    );
    let audits = audit_contexts(
        &app.suite.pool,
        "update_lead_representative_details",
        lead_id,
    )
    .await;
    assert_eq!(audits.len(), 2, "{audits:?}");
    assert_eq!(audits[0]["fields"], json!(["street"]), "{audits:?}");

    // The name parts as the identity document gives them: a surname of
    // several words stays whole (owner 2026-11-10), the contact follows.
    let (status, body) = json_request(
        router,
        "PUT",
        &staff_path,
        &staff,
        Some(json!({ "values": { "first_name": "Olena", "last_name": "von Muster" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let person = representative(&body, mother);
    assert_eq!(person["first_name"], "Olena", "{person}");
    assert_eq!(person["last_name"], "von Muster", "{person}");
    let contacts: Value = sqlx::query_scalar("SELECT trusted_contacts FROM leads WHERE id = $1")
        .bind(lead_id)
        .fetch_one(&app.suite.pool)
        .await
        .unwrap();
    let entry = contacts
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == json!(mother))
        .cloned()
        .unwrap();
    assert_eq!(entry["name"], "Olena von Muster", "{entry}");
}

#[tokio::test]
async fn both_parents_of_a_minor_are_asked_for_by_default() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pool = &app.suite.pool;
    let mother = Uuid::new_v4();
    let mother_email = address("anna.muster");
    let lead_id = minor_lead(
        &app,
        json!([{ "id": mother, "name": "Anna Muster", "relation": "mother",
                 "email": mother_email }]),
    )
    .await;
    let (_, parent) = guardian_login(&app, lead_id, mother).await;
    let request = format!("/api/v1/me/lead-requests/{lead_id}");
    let mother_path = format!("{request}/representatives/{mother}");
    let father = Uuid::new_v4();
    let father_path = format!("{request}/representatives/{father}");

    // The mother, whose login it is, is the first representative; the second
    // parent is asked for as long as nobody says otherwise.
    let (status, body) = json_request(router, "GET", &request, &parent, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["minor"], true, "{body}");
    assert_eq!(body["representation"]["has_representative"], Value::Null);
    assert_eq!(body["representation"]["custody"], "joint", "{body}");
    assert_eq!(body["representation"]["custody_stated"], false, "{body}");
    let first = representative(&body, mother);
    assert_eq!(first["slot"], "rep1", "{first}");
    assert_eq!(first["role"], "legal_representative", "{first}");
    assert_eq!(first["relation"], "mother", "{first}");
    assert_eq!(first["mine"], true, "{first}");
    assert_eq!(first["email_locked"], true, "{first}");
    assert_eq!(first["can_remove"], false, "{first}");
    assert_eq!(first["first_name"], "Anna", "{first}");
    assert_eq!(first["last_name"], "Muster", "{first}");
    assert_eq!(first["email"], json!(mother_email), "{first}");
    let mut expected = keys(
        "rep1",
        &MINOR_FIELDS
            .iter()
            .copied()
            .filter(|field| !["first_name", "last_name", "email"].contains(field))
            .collect::<Vec<_>>(),
    );
    expected.extend(keys("rep1", &PEP_FIELDS));
    expected.extend(keys("rep2", &MINOR_FIELDS));
    assert_eq!(missing_representation(&body), expected, "{body}");

    // The adult questions are not asked for a minor.
    let (status, error) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &parent,
        Some(json!({ "has_representative": false })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["field"], "has_representative", "{error}");

    // The mother completes her own data: the contact staff entered gets its
    // row. Her address is the login and stays with staff.
    let (status, error) = json_request(
        router,
        "POST",
        &mother_path,
        &parent,
        Some(json!({ "email": "andere.adresse@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["code"], "representative_email_is_login", "{error}");
    assert_eq!(error["field"], "email", "{error}");
    let (status, error) = json_request(
        router,
        "POST",
        &mother_path,
        &parent,
        Some(json!({ "role": "authorised_representative", "birth_place": "Berlin" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["code"], "representative_role_invalid", "{error}");
    let (status, body) = json_request(
        router,
        "POST",
        &mother_path,
        &parent,
        Some(complete_parent_details()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let first = representative(&body, mother);
    assert_eq!(first["birth_place"], "Berlin", "{first}");
    assert_eq!(first["citizenships"], json!(["DE"]), "{first}");
    assert_eq!(first["can_remove"], false, "{first}");
    let (origin, role): (String, String) = sqlx::query_as(
        "SELECT contact_origin, role FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2",
    )
    .bind(lead_id)
    .bind(mother)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        (origin.as_str(), role.as_str()),
        ("staff", "legal_representative")
    );
    answer_pep(router, &mother_path, &parent).await;
    let expected = keys("rep2", &MINOR_FIELDS);
    let body = json_request(router, "GET", &request, &parent, None).await.1;
    assert_eq!(missing_representation(&body), expected, "{body}");

    // She names the father. Two signers of one request need two addresses.
    let (status, error) = json_request(
        router,
        "POST",
        &father_path,
        &parent,
        Some(json!({
            "role": "legal_representative",
            "last_name": "Muster",
            "email": mother_email.to_uppercase()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["code"], "representative_email_duplicate", "{error}");
    assert_eq!(error["field"], "email", "{error}");
    let father_email = address("ben.muster");
    let mut second = complete_parent_details();
    second["role"] = json!("legal_representative");
    second["first_name"] = json!("Ben");
    second["last_name"] = json!("Muster");
    second["date_of_birth"] = json!("1984-07-09");
    second["email"] = json!(father_email);
    let (status, body) = json_request(router, "POST", &father_path, &parent, Some(second)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    answer_pep(router, &father_path, &parent).await;
    let other = representative(&body, father);
    assert_eq!(other["slot"], "rep2", "{other}");
    assert_eq!(other["relation"], "parent", "{other}");
    assert_eq!(other["mine"], false, "{other}");
    assert_eq!(other["email_locked"], false, "{other}");
    assert_eq!(other["can_remove"], true, "{other}");
    // The mother entered the father and may still correct his name and date
    // of birth (QA 2026-10-23: they locked after the first save).
    assert_eq!(other["identity_locked"], false, "{other}");
    assert_eq!(first["identity_locked"], false, "{first}");
    let (status, body) = json_request(
        router,
        "POST",
        &father_path,
        &parent,
        Some(json!({ "first_name": "Benjamin", "date_of_birth": "1984-07-10" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let other = representative(&body, father);
    assert_eq!(other["first_name"], "Benjamin", "{other}");
    assert_eq!(other["date_of_birth"], "1984-07-10", "{other}");
    assert_eq!(
        missing_representation(&body),
        Vec::<String>::new(),
        "{body}"
    );
    // Both places are taken.
    let (status, error) = json_request(
        router,
        "POST",
        &format!("{request}/representatives/{}", Uuid::new_v4()),
        &parent,
        Some(json!({ "role": "legal_representative", "last_name": "Muster" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["code"], "representative_limit", "{error}");

    // The scans of both parents; the child's own identity document is still
    // asked for and is not one of them.
    give_inquiry_consent(router, lead_id, &parent).await;
    let mut body = Value::Null;
    for path in [&mother_path, &father_path] {
        let (status, uploaded) = upload_file(
            router,
            &format!("{path}/identity-document"),
            &parent,
            "ausweis.pdf",
            "application/pdf",
            PDF,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{uploaded}");
        body = uploaded;
    }
    assert_eq!(
        missing_representation(&body),
        Vec::<String>::new(),
        "{body}"
    );
    assert!(
        missing(&body).contains(&"id_document_upload".to_string()),
        "{body}"
    );
    assert_eq!(body["identity_documents"], json!([]), "{body}");

    // The father is a trusted contact like the mother: staff can issue his
    // access, and the payer form of the mother is prefilled with her name
    // parts as she entered them.
    assert_eq!(body["payer_self_template"]["first_name"], "Anna", "{body}");
    assert_eq!(body["payer_self_template"]["last_name"], "Muster", "{body}");
    // ... and with the citizenships and the address of her own row (QA
    // 2026-10-06).
    let template = &body["payer_self_template"];
    assert_eq!(template["citizenships"], json!(["DE"]), "{body}");
    assert_eq!(template["street"], "Musterweg 1", "{body}");
    assert_eq!(template["zip"], "10115", "{body}");
    assert_eq!(template["city"], "Berlin", "{body}");
    assert_eq!(template["country"], "DE", "{body}");
    let (status, intake) = json_request(
        router,
        "GET",
        &format!("/api/v1/leads/{lead_id}/portal-intake"),
        &app.staff("patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    let people = intake["representation"]["representatives"]
        .as_array()
        .unwrap();
    assert_eq!(people.len(), 2, "{intake}");
    assert_eq!(people[0]["has_login"], true, "{intake}");
    assert_eq!(people[0]["contact_origin"], "staff", "{intake}");
    assert_eq!(people[1]["has_login"], false, "{intake}");
    assert_eq!(people[1]["contact_origin"], "portal", "{intake}");
    assert!(
        intake["guardians"]["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|candidate| candidate["trusted_contact_id"] == json!(father)),
        "{intake}"
    );

    // Removing: only a person the cabinet created, never the own login.
    let (status, error) = json_request(router, "DELETE", &mother_path, &parent, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["code"], "representative_in_use", "{error}");
    let (status, error) = json_request(
        router,
        "DELETE",
        &format!("{request}/representatives/{}", Uuid::new_v4()),
        &parent,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{error}");
    let (status, body) = json_request(router, "DELETE", &father_path, &parent, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["representation"]["representatives"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "{body}"
    );
    assert_eq!(
        missing_representation(&body),
        keys("rep2", &MINOR_FIELDS),
        "{body}"
    );
    let (contacts, rows, uploads): (Value, i64, i64) = sqlx::query_as(
        r#"SELECT trusted_contacts,
                  (SELECT count(*) FROM lead_representatives WHERE lead_id = $1),
                  (SELECT count(*) FROM lead_portal_uploads WHERE lead_id = $1)
           FROM leads WHERE id = $1"#,
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(contacts.as_array().unwrap().len(), 1, "{contacts}");
    assert_eq!(contacts[0]["id"], json!(mother), "{contacts}");
    // What the mother entered is in her contact: the name, the phone, the
    // date of birth and the address in one line.
    assert_eq!(contacts[0]["name"], "Anna Muster", "{contacts}");
    assert_eq!(contacts[0]["relation"], "mother", "{contacts}");
    assert_eq!(contacts[0]["phone"], "+49 30 000000", "{contacts}");
    assert_eq!(contacts[0]["birth_date"], "1985-03-02", "{contacts}");
    assert_eq!(
        contacts[0]["address"], "Musterweg 1, 10115 Berlin, Deutschland",
        "{contacts}"
    );
    assert_eq!((rows, uploads), (1, 1));
}

/// A child under guardianship has no parent to name first: staff state the
/// custody "guardian" with the new lead and name the guardian (Vormund) as
/// its contact (QA 2026-10-23). Without that custody the guardian relation
/// stays refused, and an adult states no custody.
#[tokio::test]
async fn a_new_minors_lead_names_its_guardian_with_the_custody_guardian() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pm = app.staff("patient_manager");
    let guardian = Uuid::new_v4();
    let lead = |date_of_birth: &str, custody: Option<&str>| {
        let mut body = json!({
            "first_name": "Mia",
            "last_name": "Muster",
            "date_of_birth": date_of_birth,
            "email": address("mia.muster"),
            "trusted_contacts": [
                { "id": guardian, "name": "Greta Vormund", "relation": "guardian",
                  "email": address("greta.vormund") },
            ],
        });
        if let Some(custody) = custody {
            body["custody"] = json!(custody);
        }
        Some(body)
    };

    let (status, error) = json_request(
        router,
        "POST",
        "/api/v1/leads",
        &pm,
        lead("2016-04-05", None),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["code"], "relation_guardian_needs_custody", "{error}");

    let (status, error) = json_request(
        router,
        "POST",
        "/api/v1/leads",
        &pm,
        lead("1980-04-05", Some("guardian")),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["field"], "custody", "{error}");

    let (status, created) = json_request(
        router,
        "POST",
        "/api/v1/leads",
        &pm,
        lead("2016-04-05", Some("guardian")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id = created["id"].as_str().unwrap();
    let (status, intake) = json_request(
        router,
        "GET",
        &format!("/api/v1/leads/{lead_id}/portal-intake"),
        &pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    assert_eq!(intake["representation"]["custody"], "guardian", "{intake}");
    assert_eq!(intake["representation"]["custody_stated"], true, "{intake}");
}

/// A contact marked as guardian (Vormund) keeps the custody "guardian" in the
/// cabinet too: the parent's change is refused with the staff endpoint's
/// code (owner 2026-10-22); GMED changes the relation first.
#[tokio::test]
async fn the_cabinet_keeps_guardian_custody_while_a_contact_is_a_guardian() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pm = app.staff("patient_manager");
    let guardian = Uuid::new_v4();
    let lead_id = minor_lead(
        &app,
        json!([
            { "id": guardian, "name": "Greta Vormund", "relation": "mother",
              "email": address("greta.vormund") },
        ]),
    )
    .await;
    let (_, login) = guardian_login(&app, lead_id, guardian).await;
    let path = format!("/api/v1/me/lead-requests/{lead_id}/representation");
    let custody = |value: Value| Some(json!({ "custody": value }));
    let set_relation = |relation: &'static str| {
        let pm = pm.clone();
        async move {
            let (_, lead) = json_request(
                router,
                "GET",
                &format!("/api/v1/leads/{lead_id}"),
                &pm,
                None,
            )
            .await;
            let mut contacts = lead["trusted_contacts"].as_array().unwrap().clone();
            contacts[0]["relation"] = json!(relation);
            let (status, saved) = json_request(
                router,
                "POST",
                &format!("/api/v1/leads/{lead_id}/update"),
                &pm,
                Some(json!({ "trusted_contacts": contacts })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{saved}");
        }
    };

    // The parent states a guardianship; staff then mark the contact as the
    // guardian (allowed under the custody "guardian").
    let (status, body) =
        json_request(router, "POST", &path, &login, custody(json!("guardian"))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["representation"]["custody"], "guardian", "{body}");
    set_relation("guardian").await;
    for other in ["joint", "sole_parent"] {
        let (status, error) =
            json_request(router, "POST", &path, &login, custody(json!(other))).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
        assert_eq!(error["code"], "relation_guardian_needs_custody", "{error}");
        assert_eq!(error["field"], "custody", "{error}");
        assert_eq!(error["contact_id"], json!(guardian), "{error}");
    }
    // Taking the statement back is no other custody either.
    let (status, error) = json_request(router, "POST", &path, &login, custody(Value::Null)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    let (_, body) = json_request(
        router,
        "GET",
        &format!("/api/v1/me/lead-requests/{lead_id}"),
        &login,
        None,
    )
    .await;
    assert_eq!(body["representation"]["custody"], "guardian", "{body}");

    // Once staff call the contact a mother again, the parent may change it.
    set_relation("mother").await;
    let (status, body) =
        json_request(router, "POST", &path, &login, custody(json!("sole_parent"))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["representation"]["custody"], "sole_parent", "{body}");
}

#[tokio::test]
async fn one_parent_alone_or_a_guardian_represents_a_minor() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pool = &app.suite.pool;
    let pm = app.staff("patient_manager");
    let (mother, stepfather) = (Uuid::new_v4(), Uuid::new_v4());
    let lead_id = minor_lead(
        &app,
        json!([
            { "id": mother, "name": "Anna Muster", "relation": "mother",
              "email": address("anna.muster") },
        ]),
    )
    .await;
    let (_, parent) = guardian_login(&app, lead_id, mother).await;
    let request = format!("/api/v1/me/lead-requests/{lead_id}");
    let custody = |value: Value| Some(json!({ "custody": value }));
    let father = Uuid::new_v4();
    let father_path = format!("{request}/representatives/{father}");

    // Staff may state the custody in the wizard; only the roles that work the
    // lead, only for a minor, and nobody is removed by it.
    let staff_path = format!("/api/v1/leads/{lead_id}/representation");
    let (status, _) = json_request(
        router,
        "POST",
        &staff_path,
        &app.staff("concierge"),
        custody(json!("joint")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, error) =
        json_request(router, "POST", &staff_path, &pm, custody(json!("both"))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["code"], "invalid_field", "{error}");
    let (status, error) = json_request(
        router,
        "POST",
        &staff_path,
        &pm,
        Some(json!({ "custody": "joint", "has_representative": true })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    let (status, stated) = json_request(
        router,
        "POST",
        &staff_path,
        &pm,
        custody(json!("sole_parent")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{stated}");
    assert_eq!(stated["representation"]["custody"], "sole_parent");
    assert_eq!(stated["representation"]["custody_stated"], true);
    assert_eq!(
        stated["representation"]["representatives"][0]["slot"], "rep1",
        "{stated}"
    );
    let events = audit_contexts(pool, "set_lead_custody", lead_id).await;
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["custody"], "sole_parent", "{events:?}");
    // The statements row is the lead's: staff's custody is no change of it.
    let (_, intake) = json_request(
        router,
        "GET",
        &format!("/api/v1/leads/{lead_id}/portal-intake"),
        &pm,
        None,
    )
    .await;
    assert!(intake["identification_updated_at"].is_null(), "{intake}");
    assert!(intake["representation_updated_at"].is_null(), "{intake}");
    assert_eq!(intake["representation"]["custody"], "sole_parent");

    // One parent alone: only the first place is asked for.
    let (status, body) = json_request(router, "GET", &request, &parent, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["representation"]["custody"], "sole_parent", "{body}");
    assert!(
        missing_representation(&body)
            .iter()
            .all(|key| key.starts_with("rep1_")),
        "{body}"
    );
    let (status, error) = json_request(
        router,
        "POST",
        &father_path,
        &parent,
        Some(json!({ "role": "legal_representative", "last_name": "Muster" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["code"], "representative_limit", "{error}");

    // Staff's custody is read-only in the cabinet (owner decision
    // 2026-10-22): the parent's change is refused, the same value is none.
    assert_eq!(
        body["representation"]["custody_set_by_staff"], true,
        "{body}"
    );
    let (status, error) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &parent,
        custody(json!("joint")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["code"], "custody_set_by_staff", "{error}");
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &parent,
        custody(json!("sole_parent")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // Staff take their statement back: the parent may state it again.
    let (status, taken_back) =
        json_request(router, "POST", &staff_path, &pm, custody(Value::Null)).await;
    assert_eq!(status, StatusCode::OK, "{taken_back}");

    // The mother says that both parents represent the child, and names the
    // father; the last statement stands.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &parent,
        custody(json!("joint")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["representation"]["custody"], "joint", "{body}");
    assert_eq!(body["representation"]["custody_stated"], true, "{body}");
    let (status, body) = json_request(
        router,
        "POST",
        &father_path,
        &parent,
        Some(json!({ "role": "legal_representative", "first_name": "Ben", "last_name": "Muster" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(representative(&body, father)["slot"], "rep2", "{body}");
    // Staff enter a further contact with a parent's relation meanwhile.
    let (_, lead) = json_request(
        router,
        "GET",
        &format!("/api/v1/leads/{lead_id}"),
        &pm,
        None,
    )
    .await;
    let mut contacts = lead["trusted_contacts"].as_array().unwrap().clone();
    contacts.push(json!({ "id": stepfather, "name": "Carl Muster", "relation": "Vater" }));
    let (status, saved) = json_request(
        router,
        "POST",
        &format!("/api/v1/leads/{lead_id}/update"),
        &pm,
        Some(json!({ "trusted_contacts": contacts })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (_, body) = json_request(router, "GET", &request, &parent, None).await;
    assert_eq!(representative(&body, stepfather)["slot"], Value::Null);
    assert_eq!(representative(&body, stepfather)["can_remove"], false);

    // Sole custody after all: the father the cabinet created goes, the
    // contact staff entered stays on file without a place in the form.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &parent,
        custody(json!("sole_parent")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let people = body["representation"]["representatives"]
        .as_array()
        .unwrap();
    assert_eq!(
        people
            .iter()
            .map(|person| (person["id"].clone(), person["slot"].clone()))
            .collect::<Vec<_>>(),
        vec![
            (json!(mother), json!("rep1")),
            (json!(stepfather), Value::Null),
        ],
        "{body}"
    );
    let events = audit_contexts(pool, "lead_portal_update_representation", lead_id).await;
    assert_eq!(
        events
            .last()
            .map(|event| event["removed_representatives"].clone()),
        Some(json!([father])),
        "{events:?}"
    );
    assert!(
        missing_representation(&body)
            .iter()
            .all(|key| key.starts_with("rep1_") && key != "rep1_authority_upload"),
        "{body}"
    );

    // Staff now request the contractual details; the initial short form
    // did not require the appointment deed or identity-document uploads.
    start_assessment(&app, lead_id).await;
    let ceo = bearer(seed_user(pool, "ceo").await, "ceo");
    let (status,asked)=json_request(router,"POST",&format!("/api/v1/leads/{lead_id}/risk-assessment/decisions"),&ceo,
        Some(json!({"decision":"request_more","reason":"Synthetic request for contract details","blocks":["G"]}))).await;
    assert_eq!(status, StatusCode::CREATED, "{asked}");
    // A guardian (Vormund) needs the appointment deed at that stage.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &parent,
        custody(json!("guardian")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["representation"]["custody"], "guardian", "{body}");
    assert!(
        missing_representation(&body).contains(&"rep1_authority_upload".to_string()),
        "{body}"
    );
    give_inquiry_consent(router, lead_id, &parent).await;
    let (status, body) = upload_file(
        router,
        &format!("{request}/representatives/{mother}/authority-document"),
        &parent,
        "bestallung.pdf",
        "application/pdf",
        PDF,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(
        !missing_representation(&body).contains(&"rep1_authority_upload".to_string()),
        "{body}"
    );
    // The file made the row of the contact staff entered.
    let origin: String = sqlx::query_scalar(
        "SELECT contact_origin FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2",
    )
    .bind(lead_id)
    .bind(mother)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(origin, "staff");
    // The custody can be taken back: both parents by default again.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &parent,
        custody(Value::Null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["representation"]["custody"], "joint", "{body}");
    assert_eq!(body["representation"]["custody_stated"], false, "{body}");
    assert_eq!(representative(&body, stepfather)["slot"], "rep2", "{body}");
}

#[tokio::test]
async fn the_representation_is_reached_only_through_the_own_request() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let (lead_id, patient) = adult_lead(&app, json!([])).await;
    let (_, stranger) = adult_lead(&app, json!([])).await;
    let request = format!("/api/v1/me/lead-requests/{lead_id}");
    let agent = Uuid::new_v4();
    // Somebody acts for the lead, not court-appointed: an authorised
    // representative (owner 2026-10-11).
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &patient,
        Some(json!({ "has_representative": true, "under_guardianship": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representatives/{agent}"),
        &patient,
        Some(json!({ "role": "authorised_representative", "last_name": "Muster" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // Another patient's request does not exist for the caller; a staff role
    // has no business on the patient's endpoints.
    let calls = [
        (
            "POST",
            format!("{request}/representation"),
            Some(json!({ "has_representative": false })),
        ),
        (
            "POST",
            format!("{request}/representatives/{agent}"),
            Some(json!({ "first_name": "Ben" })),
        ),
        ("DELETE", format!("{request}/representatives/{agent}"), None),
    ];
    for (method, path, body) in &calls {
        let (status, answer) = json_request(router, method, path, &stranger, body.clone()).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}: {answer}");
        // Staff who edit leads fill in the client's form since 2026-10-29
        // (lead_portal_api: staff_fill_in_the_cabinet_form_…); a stranger
        // still reaches nothing.
    }
    for part in ["identity-document", "authority-document"] {
        let path = format!("{request}/representatives/{agent}/{part}");
        let (status, answer) =
            upload_file(router, &path, &stranger, "a.pdf", "application/pdf", PDF).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{part}: {answer}");
    }
    // Nothing changed.
    let (_, body) = json_request(router, "GET", &request, &patient, None).await;
    assert_eq!(body["representation"]["has_representative"], true, "{body}");
    assert_eq!(representative(&body, agent)["first_name"], "", "{body}");

    // The staff endpoints are for staff who work the lead: not for the
    // patient, not for the concierge.
    let staff_remove = format!("/api/v1/leads/{lead_id}/representatives/{agent}");
    for bearer in [patient.clone(), app.staff("concierge")] {
        let (status, _) = json_request(router, "DELETE", &staff_remove, &bearer, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = json_request(
            router,
            "POST",
            &format!("/api/v1/leads/{lead_id}/representation"),
            &bearer,
            Some(json!({ "custody": "joint" })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    // Sales works the lead: the row goes, the trusted contact stays.
    let (status, removed) =
        json_request(router, "DELETE", &staff_remove, &app.staff("sales"), None).await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    assert_eq!(
        removed["representation"]["representatives"],
        json!([]),
        "{removed}"
    );
    let contacts: Value = sqlx::query_scalar("SELECT trusted_contacts FROM leads WHERE id = $1")
        .bind(lead_id)
        .fetch_one(&app.suite.pool)
        .await
        .unwrap();
    assert_eq!(contacts[0]["id"], json!(agent), "{contacts}");
    let audited = audit_contexts(&app.suite.pool, "remove_lead_representative", lead_id).await;
    assert_eq!(audited.len(), 1, "{audited:?}");
    assert_eq!(audited[0]["representative_id"], json!(agent));
    // The cabinet asks for the person again (the answers are still "yes, not
    // court-appointed") and cannot reuse the id of the contact that stayed.
    let (_, body) = json_request(router, "GET", &request, &patient, None).await;
    // The person's details are asked in the first step again.
    assert_eq!(
        missing_representation(&body),
        keys("agent", &ADULT_FIELDS),
        "{body}"
    );
    let (status, error) = json_request(
        router,
        "POST",
        &format!("{request}/representatives/{agent}"),
        &patient,
        Some(json!({ "role": "authorised_representative", "last_name": "Muster" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["code"], "representative_id_taken", "{error}");
}

#[tokio::test]
async fn staff_remove_a_parent_with_portal_data_and_access_only_from_this_child() {
    let Some(app) = test_app().await else {
        return;
    };
    let router = &app.suite.app;
    let mother = Uuid::new_v4();
    let father = Uuid::new_v4();
    let mother_email = address("anna.parent.removal");
    let mother_contact =
        json!({"id":mother,"name":"Anna Muster","email":mother_email,"relation":"parent"});
    let father_contact = json!({
        "id":father,"name":"Ben Muster","email":address("ben.parent.removal"),"relation":"parent",
        "related_patient_id":null,"phone":null,"birth_date":null,"address":null
    });
    let child = minor_lead(&app, json!([mother_contact, father_contact])).await;
    let sibling = minor_lead(&app, json!([mother_contact])).await;
    let (user_id, parent) = guardian_login(&app, child, mother).await;
    let (shared_user_id, _) = guardian_login(&app, sibling, mother).await;
    assert_eq!(user_id, shared_user_id);
    give_inquiry_consent(router, child, &parent).await;
    let (status, body) = upload_file(
        router,
        &format!("/api/v1/me/lead-requests/{child}/representatives/{mother}/identity-document"),
        &parent,
        "parent.pdf",
        "application/pdf",
        PDF,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let document = representative(&body, mother)["identity_documents"][0]["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let path = format!("/api/v1/leads/{child}/trusted-contacts/{mother}");
    for denied in [&parent, &app.staff("concierge")] {
        let (status, body) = json_request(router, "DELETE", &path, denied, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }
    let (status, body) =
        json_request(router, "DELETE", &path, &app.staff("patient_manager"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["representation"]["representatives"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        body["representation"]["representatives"][0]["id"],
        json!(father)
    );
    let (contacts, legacy_name): (Value, Option<String>) =
        sqlx::query_as("SELECT trusted_contacts, trusted_contact_name FROM leads WHERE id=$1")
            .bind(child)
            .fetch_one(&app.suite.pool)
            .await
            .unwrap();
    assert_eq!(contacts, json!([father_contact]));
    assert_eq!(legacy_name.as_deref(), Some("Ben Muster"));
    let links: Vec<(Uuid, bool)> = sqlx::query_as("SELECT lead_id, revoked_at IS NOT NULL FROM lead_portal_access WHERE user_id=$1 ORDER BY lead_id")
        .bind(user_id).fetch_all(&app.suite.pool).await.unwrap();
    assert!(links.contains(&(child, true)));
    assert!(links.contains(&(sibling, false)));
    let (status, body) = json_request(
        router,
        "GET",
        &format!("/api/v1/me/lead-requests/{child}"),
        &parent,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body) = json_request(
        router,
        "GET",
        &format!("/api/v1/me/lead-requests/{sibling}"),
        &parent,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let kept: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM documents WHERE id=$1 AND file_deleted_at IS NULL AND storage_key IS NOT NULL)")
        .bind(document).fetch_one(&app.suite.pool).await.unwrap();
    assert!(
        kept,
        "the uploaded document must remain in the lead's records"
    );
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM lead_representatives WHERE lead_id=$1 AND contact_id=$2",
    )
    .bind(child)
    .bind(mother)
    .fetch_one(&app.suite.pool)
    .await
    .unwrap();
    assert_eq!(rows, 0);
    let audit = audit_contexts(&app.suite.pool, "remove_lead_trusted_contact", child).await;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0]["representative_id"], json!(mother));
    assert_eq!(audit[0]["revoked_access_ids"].as_array().unwrap().len(), 1);
    let (status, _) =
        json_request(router, "DELETE", &path, &app.staff("patient_manager"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Removing the last contact also clears the legacy single-contact fields,
    // so reopening the wizard cannot resurrect the parent through its fallback.
    let (status, body) = json_request(
        router,
        "DELETE",
        &format!("/api/v1/leads/{child}/trusted-contacts/{father}"),
        &app.staff("sales"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (contacts, name): (Value, Option<String>) =
        sqlx::query_as("SELECT trusted_contacts, trusted_contact_name FROM leads WHERE id=$1")
            .bind(child)
            .fetch_one(&app.suite.pool)
            .await
            .unwrap();
    assert_eq!(contacts, json!([]));
    assert!(name.is_none());
}

/// A parent staff removed ("Удалить представителя") keeps the lead cabinet
/// and reads there, neutrally, that the access ended: the login's only link
/// was a parent's access, so it never lands on the patient portal of a
/// patient that does not exist (QA 2026-10-24, B-2). The other parent stays
/// a candidate with the e-mail on file.
#[tokio::test]
async fn a_removed_parent_keeps_the_lead_cabinet_and_learns_the_access_ended() {
    let Some(app) = test_app().await else {
        return;
    };
    let router = &app.suite.app;
    let pm = app.staff("patient_manager");
    let mother = Uuid::new_v4();
    let father = Uuid::new_v4();
    let father_email = address("ben.removed.parent");
    let child = minor_lead(
        &app,
        json!([
            {"id":mother,"name":"Anna Muster","email":address("anna.removed.parent"),"relation":"parent"},
            {"id":father,"name":"Ben Muster","email":father_email,"relation":"parent"},
        ]),
    )
    .await;
    let (_, parent) = guardian_login(&app, child, mother).await;
    let (status, me) = json_request(router, "GET", "/api/v1/me", &parent, None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["portal_mode"], "lead", "{me}");
    let (status, list) =
        json_request(router, "GET", "/api/v1/me/lead-requests", &parent, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["requests"].as_array().map(Vec::len), Some(1), "{list}");
    assert_eq!(list["guardian_access_ended"], false, "{list}");

    let (status, body) = json_request(
        router,
        "DELETE",
        &format!("/api/v1/leads/{child}/trusted-contacts/{mother}"),
        &pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Still the lead cabinet, with the neutral notice and its reason.
    let (status, me) = json_request(router, "GET", "/api/v1/me", &parent, None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["portal_mode"], "lead", "{me}");
    assert!(me["lead_portal"].is_null(), "{me}");
    let (status, list) =
        json_request(router, "GET", "/api/v1/me/lead-requests", &parent, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["requests"], json!([]), "{list}");
    assert_eq!(list["guardian_access_ended"], true, "{list}");
    assert_eq!(
        list["guardian_access_ended_reason"], "contact_removed",
        "{list}"
    );
    // The patient portal stays closed to the login.
    let (status, refused) =
        json_request(router, "GET", "/api/v1/me/documents", &parent, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["code"], "lead_portal_only", "{refused}");

    // The access panel keeps the other parent with the e-mail on file, so
    // staff can issue his access (B-1: a stored address is never hidden).
    let (status, intake) = json_request(
        router,
        "GET",
        &format!("/api/v1/leads/{child}/portal-intake"),
        &pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    let candidates = intake["guardians"]["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 1, "{intake}");
    assert_eq!(
        candidates[0]["trusted_contact_id"],
        json!(father),
        "{intake}"
    );
    assert_eq!(candidates[0]["email"], json!(father_email), "{intake}");
    assert!(candidates[0]["access_id"].is_null(), "{intake}");
}

#[tokio::test]
async fn a_paying_parent_snapshot_follows_representation_corrections_and_cannot_be_minor_self() {
    let Some(app) = test_app().await else {
        return;
    };
    let router = &app.suite.app;
    let mother = Uuid::new_v4();
    let email = address("payer-parent");
    let lead_id = minor_lead(
        &app,
        json!([{ "id": mother, "name": "Anna Muster", "relation": "mother", "email": email }]),
    )
    .await;
    let (_, parent) = guardian_login(&app, lead_id, mother).await;
    let request = format!("/api/v1/me/lead-requests/{lead_id}");
    let (status, refused) = json_request(
        router,
        "POST",
        &format!("{request}/payer"),
        &parent,
        Some(json!({ "payer_kind": "self" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["field"], "payer_kind");
    let (status, body) = json_request(router, "POST", &format!("{request}/payer"), &parent, Some(json!({
        "payer_kind": "third_party", "payer_type": "person", "first_name": "Anna", "last_name": "Muster", "email": email, "relationship_kind": "parent"
    }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(router, "POST", &format!("{request}/representatives/{mother}"), &parent, Some(json!({
        "first_name": "Anna", "last_name": "Muster", "citizenships": ["AT"], "street": "Testweg 2", "zip": "1010", "city": "Wien", "country": "AT"
    }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["payer"]["citizenships"], json!(["AT"]), "{body}");
    assert_eq!(body["payer"]["street"], "Testweg 2", "{body}");
    assert_eq!(body["payer"]["city"], "Wien", "{body}");
}

/// Owner 2026-11-09: after the conversion the lead's representation is
/// frozen, so the patient's later documents are not held for data that can
/// no longer be filled in (the conversion itself refuses incomplete data).
#[tokio::test]
async fn a_converted_lead_no_longer_holds_the_patients_documents() {
    let Some(app) = test_app().await else { return };
    let mother = Uuid::new_v4();
    let lead_id = minor_lead(
        &app,
        json!([{ "id": mother, "name": "Anna Muster", "relation": "mother",
                 "email": address("anna.converted") }]),
    )
    .await;
    assert!(!contract_gate_missing(&app, lead_id).await.is_empty());

    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, 'Mia', 'Muster', '2017-01-01', 'diverse', $2) RETURNING id"#,
    )
    .bind(format!(
        "P-CONV-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    ))
    .bind(app.suite.admin_id)
    .fetch_one(&app.suite.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE leads SET converted_patient_id = $2 WHERE id = $1")
        .bind(lead_id)
        .bind(patient_id)
        .execute(&app.suite.pool)
        .await
        .unwrap();
    let (_, body) = json_request(
        &app.suite.app,
        "POST",
        "/api/v1/framework-contracts",
        &app.staff("patient_manager"),
        Some(json!({ "patient_id": patient_id, "status": "draft" })),
    )
    .await;
    assert_ne!(body["code"], "representative_details_incomplete", "{body}");
}

/// QA 2026-11-11 (F1): an unfinished or archived repeat intake of a child is
/// another request; its missing parent data never hold the documents of the
/// patient's existing orders. The draft itself stays gated.
#[tokio::test]
async fn a_childs_unfinished_or_archived_repeat_intake_does_not_hold_other_documents() {
    let Some(app) = test_app().await else { return };
    let pool = &app.suite.pool;
    let mother = || {
        json!([{ "id": Uuid::new_v4(), "name": "Anna Muster", "relation": "mother",
                 "email": address("anna.repeat") }])
    };
    let original = minor_lead(&app, mother()).await;
    let open_draft = minor_lead(&app, mother()).await;
    let archived_draft = minor_lead(&app, mother()).await;
    // The open draft's own documents need its data.
    assert!(!contract_gate_missing(&app, open_draft).await.is_empty());

    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, 'Mia', 'Muster', '2017-01-01', 'diverse', $2) RETURNING id"#,
    )
    .bind(format!(
        "P-REP-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    ))
    .bind(app.suite.admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE leads SET converted_patient_id = $2, prospect_patient_id = $2 WHERE id = $1",
    )
    .bind(original)
    .bind(patient_id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by, source_lead_id)
           VALUES ($1, $2, 'execution', 'active', $3, $4)"#,
    )
    .bind(format!(
        "ORD-REP-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    ))
    .bind(patient_id)
    .bind(app.suite.admin_id)
    .bind(original)
    .execute(pool)
    .await
    .unwrap();
    for draft in [open_draft, archived_draft] {
        sqlx::query(
            "UPDATE leads SET repeat_patient_id = $2, prospect_patient_id = $2 WHERE id = $1",
        )
        .bind(draft)
        .bind(patient_id)
        .execute(pool)
        .await
        .unwrap();
    }
    sqlx::query("UPDATE leads SET qualification_status = 'archived' WHERE id = $1")
        .bind(archived_draft)
        .execute(pool)
        .await
        .unwrap();

    let (status, body) = json_request(
        &app.suite.app,
        "POST",
        "/api/v1/framework-contracts",
        &bearer(app.suite.admin_id, "ceo"),
        Some(json!({ "patient_id": patient_id, "status": "draft" })),
    )
    .await;
    assert_ne!(status, StatusCode::FORBIDDEN, "{body}");
    assert_ne!(body["code"], "representative_details_incomplete", "{body}");
}

/// What the contract gate (creating a framework contract) still misses of
/// the lead's representatives.
async fn contract_gate_missing(app: &TestApp, lead_id: Uuid) -> Vec<String> {
    let (status, body) = json_request(
        &app.suite.app,
        "POST",
        "/api/v1/framework-contracts",
        &app.staff("patient_manager"),
        Some(json!({ "lead_id": lead_id, "status": "draft" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "representative_details_incomplete", "{body}");
    body["missing"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn staff_upload_a_parents_identity_document_in_the_wizard() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pool = &app.suite.pool;
    let pm = app.staff("patient_manager");
    let mother = Uuid::new_v4();
    let lead_id = minor_lead(
        &app,
        json!([{ "id": mother, "name": "Anna Muster", "relation": "mother",
                 "email": address("anna.muster") }]),
    )
    .await;
    let (_, parent) = guardian_login(&app, lead_id, mother).await;
    let stranger = Uuid::new_v4();
    let other_lead = minor_lead(
        &app,
        json!([{ "id": stranger, "name": "Eva Fremd", "relation": "mother",
                 "email": address("eva.fremd") }]),
    )
    .await;
    let path = format!("/api/v1/leads/{lead_id}/representatives/{mother}/identity-document");
    assert!(
        contract_gate_missing(&app, lead_id)
            .await
            .contains(&"rep1_id_upload".to_string())
    );

    // Only staff who work the lead: not the parent's cabinet login.
    let (status, body) = upload_file(
        router,
        &path,
        &parent,
        "ausweis.pdf",
        "application/pdf",
        PDF,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    // Only a representative of this lead.
    for foreign in [stranger, Uuid::new_v4()] {
        let (status, body) = upload_file(
            router,
            &format!("/api/v1/leads/{lead_id}/representatives/{foreign}/identity-document"),
            &pm,
            "ausweis.pdf",
            "application/pdf",
            PDF,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    }
    let (status, body) = upload_file(
        router,
        &format!("/api/v1/leads/{other_lead}/representatives/{mother}/identity-document"),
        &pm,
        "ausweis.pdf",
        "application/pdf",
        PDF,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let stored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM documents WHERE lead_id = ANY($1) AND art = 'representative_identity'",
    )
    .bind(vec![lead_id, other_lead])
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(stored, 0);

    // The request was sent before staff upload (DEV audit 2026-10-23): staff's
    // file is no change by the lead, so the lead is not asked to send again
    // and the Patientenformular is not refused.
    sqlx::query("UPDATE leads SET portal_submitted_at = clock_timestamp() WHERE id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();

    // Staff upload the mother's scan: the gate no longer asks for it.
    let (status, body) =
        upload_file(router, &path, &pm, "ausweis.pdf", "application/pdf", PDF).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, intake) = json_request(
        router,
        "GET",
        &format!("/api/v1/leads/{lead_id}/portal-intake"),
        &pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    assert_eq!(intake["changed_since_submit"], false, "{intake}");
    let document_id: Uuid = body["document_id"].as_str().unwrap().parse().unwrap();
    let files = representative(&body, mother)["identity_documents"].clone();
    assert_eq!(files.as_array().map(Vec::len), Some(1), "{body}");
    assert_eq!(files[0]["id"], json!(document_id), "{body}");
    assert_eq!(files[0]["uploaded_by_staff"], true, "{body}");
    assert!(
        !contract_gate_missing(&app, lead_id)
            .await
            .contains(&"rep1_id_upload".to_string())
    );
    let (access_kind, reviewed, consent, name, art): (
        String,
        bool,
        Option<Uuid>,
        String,
        String,
    ) = sqlx::query_as(
        r#"SELECT u.access_kind, u.reviewed_at IS NOT NULL, u.consent_record_id, d.auto_name, d.art
           FROM lead_portal_uploads u JOIN documents d ON d.id = u.document_id
           WHERE u.document_id = $1 AND u.representative_id = $2"#,
    )
    .bind(document_id)
    .bind(mother)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(access_kind, "staff");
    assert!(reviewed);
    assert_eq!(consent, None);
    assert_eq!(name, "Ausweisdokument – Anna Muster");
    assert_eq!(art, "representative_identity");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'staff_upload_representative_identity' AND entity_id = $1",
    )
    .bind(document_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    // The parent sees the file in the cabinet but cannot remove it.
    let (status, request) = json_request(
        router,
        "GET",
        &format!("/api/v1/me/lead-requests/{lead_id}"),
        &parent,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{request}");
    let cabinet = representative(&request, mother)["identity_documents"].clone();
    assert_eq!(cabinet[0]["uploaded_by_staff"], true, "{request}");
    assert_eq!(cabinet[0]["can_delete"], false, "{request}");
}

/// Walk-through 2026-10-24: a minor's lead filled by staff ("Заполняю сам",
/// no parent login) was refused the framework contract for the parent's
/// citizenship and structured address, which the staff card could not take.
/// The card's details reach the place the contract's check reads.
#[tokio::test]
async fn staff_enter_a_parents_citizenship_and_address_for_the_contract() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let mother = Uuid::new_v4();
    let lead_id = minor_lead(
        &app,
        json!([{ "id": mother, "name": "Anna Muster", "relation": "mother",
                 "email": address("anna.staff"), "phone": "+49 30 123456",
                 "address": "Musterweg 1, Berlin" }]),
    )
    .await;
    let structured = keys(
        "rep1",
        &["citizenships", "street", "zip", "city", "country"],
    );
    let before = contract_gate_missing(&app, lead_id).await;
    for key in &structured {
        assert!(before.contains(key), "{key} {before:?}");
    }
    let (status, body) = json_request(
        router,
        "PUT",
        &format!("/api/v1/leads/{lead_id}/representatives/{mother}/details"),
        &app.staff("patient_manager"),
        Some(json!({
            "values": { "citizenships": ["ua", "DE"], "street": "Musterweg 1",
                        "zip": "10115", "city": "Berlin", "country": "DE" },
            "base": { "citizenships": [], "street": "", "zip": "", "city": "", "country": "" },
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let person = representative(&body, mother);
    assert_eq!(person["citizenships"], json!(["UA", "DE"]), "{person}");
    let after = contract_gate_missing(&app, lead_id).await;
    for key in &structured {
        assert!(!after.contains(key), "{key} {after:?}");
    }
}

/// The trigger of the assessment with this key on the representative.
fn representative_trigger(assessment: &Value, key: &str) -> Value {
    assessment["triggers"]
        .as_array()
        .unwrap_or_else(|| panic!("no triggers: {assessment}"))
        .iter()
        .find(|trigger| trigger["key"] == key && trigger["subject"] == "representative")
        .cloned()
        .unwrap_or_else(|| panic!("no {key} of a representative: {assessment}"))
}

async fn risk_assessment(app: &TestApp, lead_id: Uuid) -> Value {
    let (status, body) = json_request(
        &app.suite.app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/risk-assessment"),
        &app.staff("patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

/// Staff's reassessments of the lead that raised it (not the reads).
async fn staff_raises(pool: &PgPool, lead_id: Uuid) -> i64 {
    sqlx::query_scalar(
        r#"SELECT count(*) FROM lead_risk_events
           WHERE lead_id = $1 AND kind = 'raised' AND cause = 'staff'"#,
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// F-11 (DEV QA 2026-10-25): staff rename a minor's parent in the wizard and
/// change the citizenship from RU (list 1) to IR (list 2). The save of the
/// contacts carries the citizenships with the contact; the parent's row takes
/// the new name and IR, the assessment follows in the same transaction, and a
/// key the server cannot take refuses the save naming the contact and key.
#[tokio::test]
async fn a_wizard_save_writes_a_parents_new_name_and_citizenship_to_the_row_and_the_risk() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let staff = app.staff("patient_manager");
    let (mother, aunt) = (Uuid::new_v4(), Uuid::new_v4());
    let mother_email = address("elena.paralleli");
    let aunt_entry = json!({ "id": aunt, "name": "Tina Paralleli", "relation": "relative",
                             "email": null, "phone": "+49 30 654321", "birth_date": null,
                             "address": null, "related_patient_id": null });
    let mother_entry = |name: &str| {
        json!({ "id": mother, "name": name, "relation": "mother", "email": mother_email,
                "phone": "+49 30 123456", "birth_date": "1984-02-03", "address": null,
                "related_patient_id": null })
    };
    let lead_id = minor_lead(
        &app,
        json!([mother_entry("Elena Paralleli"), aunt_entry.clone()]),
    )
    .await;
    // The mother receives the invoices: her data count for the risk (owner 2026-11-02).
    let (status, body) = set_billing_role(router, &staff, lead_id, mother, true, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The new parent card's details, written after the lead exists.
    let (status, body) = json_request(
        router,
        "PUT",
        &format!("/api/v1/leads/{lead_id}/representatives/{mother}/details"),
        &staff,
        Some(json!({ "values": { "citizenships": ["RU"] }, "base": { "citizenships": [] } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    start_assessment(&app, lead_id).await;
    let started = risk_assessment(&app, lead_id).await;
    let t1 = representative_trigger(&started, "T1");
    assert_eq!(t1["variant"], "list_1", "{t1}");
    assert_eq!(t1["representative_id"], json!(mother), "{t1}");
    let raises_before = staff_raises(&app.suite.pool, lead_id).await;

    let update_path = format!("/api/v1/leads/{lead_id}/update");
    let update = |contacts: Value, base: Value| {
        json_request(
            router,
            "POST",
            &update_path,
            &staff,
            Some(json!({ "trusted_contacts": contacts, "trusted_contacts_base": base })),
        )
    };
    let mut loaded_mother = mother_entry("Elena Paralleli");
    loaded_mother["citizenships"] = json!(["RU"]);
    let base = json!([loaded_mother, aunt_entry.clone()]);

    // Refused, nothing written: a key of somebody who does not act for the
    // child, and a code that is no country.
    let mut aunt_with_country = aunt_entry.clone();
    aunt_with_country["citizenships"] = json!(["IR"]);
    let (status, refusal) = update(
        json!([mother_entry("Elena Paralleli"), aunt_with_country]),
        base.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refusal}");
    assert_eq!(refusal["code"], "trusted_contact_not_representative");
    assert_eq!(refusal["contact_id"], json!(aunt), "{refusal}");
    assert_eq!(refusal["contact_field"], "citizenships", "{refusal}");
    let mut renamed = mother_entry("Elena Maria Paralleli");
    renamed["citizenships"] = json!(["XX"]);
    let (status, refusal) = update(json!([renamed, aunt_entry.clone()]), base.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refusal}");
    assert_eq!(refusal["contact_id"], json!(mother), "{refusal}");
    assert_eq!(refusal["contact_field"], "citizenships", "{refusal}");
    let name: String =
        sqlx::query_scalar("SELECT trusted_contacts -> 0 ->> 'name' FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_one(&app.suite.pool)
            .await
            .unwrap();
    assert_eq!(name, "Elena Paralleli", "a refused save writes nothing");

    // The rename and RU → IR in one save.
    let mut renamed = mother_entry("Elena Maria Paralleli");
    renamed["citizenships"] = json!(["ir"]);
    let (status, body) = update(json!([renamed, aunt_entry.clone()]), base.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row: (Option<String>, Option<String>, Vec<String>, String) = sqlx::query_as(
        r#"SELECT first_name, last_name, citizenships, contact_origin
           FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2"#,
    )
    .bind(lead_id)
    .bind(mother)
    .fetch_one(&app.suite.pool)
    .await
    .unwrap();
    assert_eq!(row.0.as_deref(), Some("Elena Maria"));
    assert_eq!(row.1.as_deref(), Some("Paralleli"));
    assert_eq!(row.2, vec!["IR".to_string()]);
    assert_eq!(row.3, "staff");
    // Reassessed by the save itself, before anybody reads the assessment.
    assert!(
        staff_raises(&app.suite.pool, lead_id).await > raises_before,
        "the save reassesses the risk"
    );
    let after = risk_assessment(&app, lead_id).await;
    let t1 = representative_trigger(&after, "T1");
    assert_eq!(t1["variant"], "list_2", "{t1}");
    assert_eq!(t1["points"], 4, "{t1}");
    assert_eq!(t1["representative_id"], json!(mother), "{t1}");
    assert_eq!(t1["representative_name"], "Elena Maria Paralleli", "{t1}");
    assert_eq!(after["level"], 2, "{after}");
    let audits = audit_contexts(
        &app.suite.pool,
        "update_lead_representative_details",
        lead_id,
    )
    .await;
    assert!(
        audits
            .iter()
            .any(|context| context["source"] == "trusted_contacts"
                && context["fields"] == json!(["citizenships"])),
        "{audits:?}"
    );

    // A save from the older load leaves a key sent as loaded alone: the
    // stored IR stays.
    let (status, body) = update(
        json!([
            loaded_mother_again(&mother_entry("Elena Maria Paralleli")),
            aunt_entry
        ]),
        json!([loaded_mother_again(&mother_entry("Elena Maria Paralleli"))]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT citizenships FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2",
    )
    .bind(lead_id)
    .bind(mother)
    .fetch_one(&app.suite.pool)
    .await
    .unwrap();
    assert_eq!(stored, vec!["IR".to_string()]);
}

/// The contact as a wizard loaded it before the change: citizenship RU.
fn loaded_mother_again(entry: &Value) -> Value {
    let mut entry = entry.clone();
    entry["citizenships"] = json!(["RU"]);
    entry
}

/// F-11: a staff correction of a parent's citizenship in the details form
/// reassesses the risk at once, as the cabinet's change does.
#[tokio::test]
async fn a_staff_details_correction_reassesses_the_risk() {
    let Some(app) = test_app().await else { return };
    let mother = Uuid::new_v4();
    let lead_id = minor_lead(
        &app,
        json!([{ "id": mother, "name": "Anna Muster", "relation": "mother",
                 "email": address("anna.risk"), "phone": "+49 30 123456" }]),
    )
    .await;
    // The mother receives the invoices: her data count for the risk (owner 2026-11-02).
    let (status, body) = set_billing_role(
        &app.suite.app,
        &app.staff("patient_manager"),
        lead_id,
        mother,
        true,
        false,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    start_assessment(&app, lead_id).await;
    let raises_before = staff_raises(&app.suite.pool, lead_id).await;
    let (status, body) = json_request(
        &app.suite.app,
        "PUT",
        &format!("/api/v1/leads/{lead_id}/representatives/{mother}/details"),
        &app.staff("patient_manager"),
        Some(json!({ "values": { "citizenships": ["IR"] }, "base": { "citizenships": [] } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(staff_raises(&app.suite.pool, lead_id).await > raises_before);
    let t1 = representative_trigger(&risk_assessment(&app, lead_id).await, "T1");
    assert_eq!(t1["variant"], "list_2", "{t1}");
    assert_eq!(t1["representative_id"], json!(mother), "{t1}");
}

/// Staff fill in a minor's form for the client (owner 2026-10-30): staff are
/// none of the parents, so they name the parent who receives the invoice and
/// that parent pays; they upload both parents' identity copies; and a parent
/// they add is the mother or the father, as the wizard reads it.
#[tokio::test]
async fn staff_fill_in_a_two_parent_minors_form_as_the_parents_do() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let staff = app.staff("patient_manager");
    let mother = Uuid::new_v4();
    let lead = minor_lead(
        &app,
        json!([{ "id": mother, "name": "Anna Muster", "relation": "mother",
                 "email": address("anna.staff-form") }]),
    )
    .await;
    let base = format!("/api/v1/me/lead-requests/{lead}");

    // The other parent added in the client's form is the father, not
    // "parent, role not stated".
    let father = Uuid::new_v4();
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{base}/representatives/{father}"),
        &staff,
        Some(json!({ "role": "legal_representative", "first_name": "Ben",
                     "last_name": "Muster", "relation": "father" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["access_kind"], "staff", "{body}");
    assert_eq!(
        representative(&body, father)["relation"],
        "father",
        "{body}"
    );
    assert_eq!(representative(&body, father)["slot"], "rep2", "{body}");
    let contacts: Value = sqlx::query_scalar("SELECT trusted_contacts FROM leads WHERE id = $1")
        .bind(lead)
        .fetch_one(&app.suite.pool)
        .await
        .unwrap();
    let entry = contacts
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == json!(father))
        .cloned()
        .unwrap_or_else(|| panic!("no father entry: {contacts}"));
    assert_eq!(entry["relation"], "father", "{entry}");
    // Mother or father only.
    let (status, error) = json_request(
        router,
        "POST",
        &format!("{base}/representatives/{father}"),
        &staff,
        Some(json!({ "relation": "uncle" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["field"], "relation", "{error}");

    // Staff upload both parents' identity copies once the client's consent is recorded.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{base}/consent"),
        &staff,
        Some(
            json!({ "purpose": "lead_inquiry_processing", "version": CONSENT_VERSION,
                     "language": "ru", "recorded_how": "phone" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    for parent in [mother, father] {
        let (status, uploaded) = upload_file(
            router,
            &format!("{base}/representatives/{parent}/identity-document"),
            &staff,
            "ausweis.pdf",
            "application/pdf",
            PDF,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{uploaded}");
        assert_eq!(
            representative(&uploaded, parent)["identity_documents"]
                .as_array()
                .map(Vec::len),
            Some(1),
            "{uploaded}"
        );
    }

    // "One of the parents" receives the invoice and pays: staff name which.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{base}/billing"),
        &staff,
        Some(json!({ "invoice_recipient": "self", "invoice_recipient_is_payer": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        missing(&body).contains(&"recipient_representative_id".into()),
        "Two parents and staff are none of them: {body}"
    );
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{base}/billing"),
        &staff,
        Some(json!({ "recipient_representative_id": father })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["billing"]["recipient"]["name"], "Ben Muster", "{body}");
    assert!(
        !missing(&body).contains(&"recipient_representative_id".into()),
        "{body}"
    );
    assert!(!missing(&body).contains(&"payer_kind".into()), "{body}");
    assert_eq!(body["payer"]["payer_kind"], "representative", "{body}");
    assert_eq!(
        body["payer"]["payer_representative_id"],
        json!(father),
        "{body}"
    );

    // The father receives the invoice, the mother pays: named by id, never a third party.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{base}/billing"),
        &staff,
        Some(json!({ "invoice_recipient_is_payer": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{base}/payer"),
        &staff,
        Some(json!({ "payer_kind": "representative", "payer_representative_id": mother })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!missing(&body).contains(&"payer_kind".into()), "{body}");
    assert_eq!(
        body["payer"]["payer_representative_id"],
        json!(mother),
        "{body}"
    );
}

/// Owner 2026-11-02: the staff dialog of a parent says whether the parent
/// receives the invoice, pays, both or neither. It writes the lead's one
/// recipient and payer, audited. Every parent is screened; the roles are
/// noted for the risk triggers.
#[tokio::test]
async fn a_parents_billing_role_names_recipient_and_payer_and_drives_screening() {
    use gmed_server::sanctions::screening;

    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let staff = app.staff("patient_manager");
    let mother = Uuid::new_v4();
    let father = Uuid::new_v4();
    let lead = minor_lead(
        &app,
        json!([
            { "id": mother, "name": "Anna Muster", "relation": "mother",
              "email": address("anna.billing-role") },
            { "id": father, "name": "Ben Muster", "relation": "father",
              "email": address("ben.billing-role") }
        ]),
    )
    .await;
    let role = |person: Uuid, receives: bool, pays: bool| {
        set_billing_role(router, &staff, lead, person, receives, pays)
    };
    let screened = || async {
        let mut refs: Vec<(String, String)> = screening::load_lead_subjects(&app.suite.pool, lead)
            .await
            .unwrap()
            .unwrap()
            .subjects
            .into_iter()
            .filter(|subject| subject.kind == screening::SubjectKind::LeadGuardian)
            .map(|subject| (subject.subject_ref, subject.relation.unwrap_or_default()))
            .collect();
        refs.sort();
        refs.into_iter()
            .map(|(_, relation)| relation)
            .collect::<Vec<_>>()
    };
    // In the order of the contact ids: the mother's and the father's notes.
    let notes = |mother_note: &str, father_note: &str| {
        let mut pairs = vec![
            (mother.to_string(), mother_note.to_string()),
            (father.to_string(), father_note.to_string()),
        ];
        pairs.sort();
        pairs.into_iter().map(|(_, note)| note).collect::<Vec<_>>()
    };
    // No role named yet: both screened, without a role.
    assert_eq!(screened().await, notes("mother", "father"));

    // Everything on the mother: the father is screened all the same.
    let (status, body) = role(mother, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({ "receives_invoice": true, "pays": true }));
    let stored: (String, bool, Option<Uuid>) = sqlx::query_as(
        "SELECT recipient, recipient_is_payer, representative_contact_id
         FROM lead_invoice_recipients WHERE lead_id = $1",
    )
    .bind(lead)
    .fetch_one(&app.suite.pool)
    .await
    .unwrap();
    assert_eq!(stored, ("self".into(), true, Some(mother)));
    let payer: (String, Option<Uuid>) = sqlx::query_as(
        "SELECT payer_kind, payer_representative_id FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead)
    .fetch_one(&app.suite.pool)
    .await
    .unwrap();
    assert_eq!(payer, ("representative".into(), Some(mother)));
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log
         WHERE entity_type = 'lead' AND entity_id = $1
           AND action = 'update_lead_invoice_recipient'",
    )
    .bind(lead)
    .fetch_one(&app.suite.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    assert_eq!(
        screened().await,
        notes("mother; invoice_recipient; payer", "father")
    );

    // The father has no role: nothing changes.
    let (status, body) = role(father, false, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({ "receives_invoice": false, "pays": false }));

    // The paying mother cannot just stop paying.
    let (status, body) = role(mother, true, false).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "payer_still_this_parent");

    // The paying parent is the Auftraggeber and receives the invoice; the
    // other parent never does (owner 2026-11-03).
    let (status, body) = role(father, false, true).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "recipient_not_contracting");
    let (status, body) = role(father, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({ "receives_invoice": true, "pays": true }));
    let stored: (Option<Uuid>, bool) = sqlx::query_as(
        "SELECT representative_contact_id, recipient_is_payer
         FROM lead_invoice_recipients WHERE lead_id = $1",
    )
    .bind(lead)
    .fetch_one(&app.suite.pool)
    .await
    .unwrap();
    assert_eq!(stored, (Some(father), true));
    assert_eq!(
        screened().await,
        notes("mother", "father; invoice_recipient; payer")
    );
    let (status, body) = role(mother, true, false).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "recipient_not_contracting");

    // The paying father no longer receives it: the answer is cleared, the
    // cabinet asks again; both stay screened.
    let (status, body) = role(father, false, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let recipients: i64 =
        sqlx::query_scalar("SELECT count(*) FROM lead_invoice_recipients WHERE lead_id = $1")
            .bind(lead)
            .fetch_one(&app.suite.pool)
            .await
            .unwrap();
    assert_eq!(recipients, 0);
    assert_eq!(screened().await, notes("mother", "father; payer"));

    // Only a parent of the child has these roles.
    let (status, body) = role(Uuid::new_v4(), true, false).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "billing_role_not_a_parent");
}

async fn set_billing_role(
    router: &axum::Router,
    staff: &str,
    lead: Uuid,
    person: Uuid,
    receives: bool,
    pays: bool,
) -> (StatusCode, Value) {
    json_request(
        router,
        "PUT",
        &format!("/api/v1/leads/{lead}/representatives/{person}/billing-role"),
        staff,
        Some(json!({ "receives_invoice": receives, "pays": pays })),
    )
    .await
}

/// QA 2026-11-30, A-18/B-2: a login whose only request staff archived stays
/// in the lead cabinet, which says the request is closed, instead of landing
/// on a patient portal of a patient that does not exist. Reopening the
/// request brings it back.
#[tokio::test]
async fn an_archived_request_keeps_its_logins_in_the_closed_cabinet() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pm = app.staff("patient_manager");
    let (adult, own_login) = adult_lead(&app, json!([])).await;
    let mother = Uuid::new_v4();
    let child = minor_lead(
        &app,
        json!([
            { "id": mother, "name": "Anna Muster", "relation": "mother",
              "email": address("anna.archived") }
        ]),
    )
    .await;
    let (_, parent) = guardian_login(&app, child, mother).await;

    for (lead, login) in [(adult, &own_login), (child, &parent)] {
        let (status, body) = json_request(
            router,
            "POST",
            &format!("/api/v1/leads/{lead}/failed-flow"),
            &pm,
            Some(json!({ "resolution": "archive", "reason": "Kein Kontakt" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let (status, me) = json_request(router, "GET", "/api/v1/me", login, None).await;
        assert_eq!(status, StatusCode::OK, "{me}");
        assert_eq!(me["portal_mode"], "lead", "{me}");
        let (status, list) =
            json_request(router, "GET", "/api/v1/me/lead-requests", login, None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list["requests"], json!([]), "{list}");
        assert_eq!(list["request_archived"], true, "{list}");
        // The archive rule of 2026-11-29 stays: the request is not served.
        let (status, _) = json_request(
            router,
            "GET",
            &format!("/api/v1/me/lead-requests/{lead}"),
            login,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        // No patient portal behind it.
        let (status, refused) =
            json_request(router, "GET", "/api/v1/me/invoices", login, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
        assert_eq!(refused["code"], "lead_portal_only", "{refused}");

        // Back in work: the request is served again.
        let (status, body) = json_request(
            router,
            "POST",
            &format!("/api/v1/leads/{lead}/qualify"),
            &pm,
            Some(json!({ "status": "in_progress" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, list) =
            json_request(router, "GET", "/api/v1/me/lead-requests", login, None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list["requests"].as_array().map(Vec::len), Some(1), "{list}");
        assert_eq!(list["request_archived"], false, "{list}");
    }
}

/// QA 2026-11-30, B-1/B-3: staff name the parent who keeps the custody alone
/// (not the first listed), and the parent who no longer represents the child
/// gets no access again. Owner 2026-11-30: while the parent who loses the
/// custody pays or receives the invoices, the change is refused; staff name
/// the other parent first.
#[tokio::test]
async fn sole_custody_names_the_parent_and_keeps_the_other_out() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pool = &app.suite.pool;
    let pm = app.staff("patient_manager");
    let (father, mother) = (Uuid::new_v4(), Uuid::new_v4());
    let lead = minor_lead(
        &app,
        json!([
            { "id": father, "name": "Jonas Becker", "relation": "father",
              "email": address("jonas.sole-custody") },
            { "id": mother, "name": "Maria Becker", "relation": "mother",
              "email": address("maria.sole-custody") }
        ]),
    )
    .await;
    // The father's login is the older one: without a choice he stayed.
    guardian_login(&app, lead, father).await;
    guardian_login(&app, lead, mother).await;
    let (status, body) = set_billing_role(router, &pm, lead, father, true, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let path = format!("/api/v1/leads/{lead}/representation");
    let sole_for = |parent: Uuid| Some(json!({ "custody": "sole_parent", "custodian_id": parent }));
    let custody_row = || async {
        sqlx::query_as::<_, (Option<String>, Option<Uuid>)>(
            "SELECT custody, sole_custodian_contact_id FROM lead_gwg_declarations WHERE lead_id = $1",
        )
        .bind(lead)
        .fetch_optional(pool)
        .await
        .unwrap()
    };

    // The parent is named only with "one parent alone", and is a parent.
    let (status, body) = json_request(
        router,
        "POST",
        &path,
        &pm,
        Some(json!({ "custody": "joint", "custodian_id": mother })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = json_request(router, "POST", &path, &pm, sole_for(Uuid::new_v4())).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "custodian_not_a_parent", "{body}");

    let billing_rows = || async {
        let recipient: Option<Option<Uuid>> = sqlx::query_scalar(
            "SELECT representative_contact_id FROM lead_invoice_recipients WHERE lead_id = $1",
        )
        .bind(lead)
        .fetch_optional(pool)
        .await
        .unwrap();
        let payer: Option<Option<Uuid>> = sqlx::query_scalar(
            "SELECT payer_representative_id FROM lead_payer_declarations WHERE lead_id = $1",
        )
        .bind(lead)
        .fetch_optional(pool)
        .await
        .unwrap();
        (recipient.flatten(), payer.flatten())
    };
    assert_eq!(billing_rows().await.0, Some(father));

    // The father receives the invoices: he cannot lose the custody before
    // staff name another recipient (owner 2026-11-30). Nothing changes.
    let (status, body) = json_request(router, "POST", &path, &pm, sole_for(mother)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "custody_change_payer_role", "{body}");
    assert_eq!(body["contact_id"], json!(father), "{body}");
    assert_eq!(body["role"], "invoice_recipient", "{body}");
    assert_ne!(
        custody_row()
            .await
            .and_then(|(custody, _)| custody)
            .as_deref(),
        Some("sole_parent")
    );
    let father_access_open: bool = sqlx::query_scalar(
        "SELECT bool_or(revoked_at IS NULL) FROM lead_portal_access
         WHERE lead_id = $1 AND trusted_contact_id = $2",
    )
    .bind(lead)
    .bind(father)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(father_access_open);
    // Paying refuses it as well.
    let (status, body) = set_billing_role(router, &pm, lead, father, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(billing_rows().await, (Some(father), Some(father)));
    let (status, body) = json_request(router, "POST", &path, &pm, sole_for(mother)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["role"], "payer", "{body}");
    // Staff name the mother: she pays and receives the invoices.
    let (status, body) = set_billing_role(router, &pm, lead, mother, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(billing_rows().await, (Some(mother), Some(mother)));

    // The mother keeps the custody alone, although the father's login is
    // older.
    let (status, body) = json_request(router, "POST", &path, &pm, sole_for(mother)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let slot_of = |body: &Value, person: Uuid| {
        body["representation"]["representatives"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["id"] == person.to_string())
            .map(|entry| entry["slot"].clone())
            .unwrap_or(Value::Null)
    };
    assert_eq!(slot_of(&body, mother), json!("rep1"), "{body}");
    assert_eq!(slot_of(&body, father), Value::Null, "{body}");
    assert_eq!(
        custody_row().await,
        Some((Some("sole_parent".into()), Some(mother)))
    );
    let father_revoked: bool = sqlx::query_scalar(
        "SELECT bool_and(revoked_at IS NOT NULL) FROM lead_portal_access
         WHERE lead_id = $1 AND trusted_contact_id = $2",
    )
    .bind(lead)
    .bind(father)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(father_revoked);

    // B-1: the father gets no access again, and staff are not offered one.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("/api/v1/leads/{lead}/portal-guardians"),
        &pm,
        Some(json!({ "trusted_contact_id": father })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "guardian_not_representing", "{body}");
    let (status, intake) = json_request(
        router,
        "GET",
        &format!("/api/v1/leads/{lead}/portal-intake"),
        &pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    let represents = |person: Uuid| {
        intake["guardians"]["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["trusted_contact_id"] == person.to_string())
            .map(|entry| entry["represents"].clone())
    };
    assert_eq!(represents(father), Some(json!(false)), "{intake}");
    assert_eq!(represents(mother), Some(json!(true)), "{intake}");
    // The mother, who keeps the custody, pays and receives the invoices.
    assert_eq!(billing_rows().await, (Some(mother), Some(mother)));
    let paying = || async {
        let (status, body) = json_request(
            router,
            "GET",
            &format!("/api/v1/leads/{lead}/identification-status"),
            &pm,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["payer"]["same_person_as"].clone()
    };
    assert_eq!(
        paying().await,
        json!(format!("representative:{mother}")),
        "the mother pays"
    );

    // Naming the father as the one parent instead takes the custody from
    // the paying mother: refused as well.
    let (status, body) = json_request(router, "POST", &path, &pm, sole_for(father)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "custody_change_payer_role", "{body}");
    assert_eq!(body["contact_id"], json!(mother), "{body}");
    assert_eq!(
        custody_row().await,
        Some((Some("sole_parent".into()), Some(mother)))
    );

    // Staying with "one parent alone" keeps the named parent.
    let (status, body) = json_request(
        router,
        "POST",
        &path,
        &pm,
        Some(json!({ "custody": "sole_parent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(slot_of(&body, mother), json!("rep1"), "{body}");
    // Back to both parents: the name goes with "one parent alone".
    let (status, body) = json_request(
        router,
        "POST",
        &path,
        &pm,
        Some(json!({ "custody": "joint" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(custody_row().await, Some((Some("joint".into()), None)));
    // Both parents again: the mother stays the paying parent.
    assert_eq!(billing_rows().await, (Some(mother), Some(mother)));
    assert_eq!(
        paying().await,
        json!(format!("representative:{mother}")),
        "the mother still pays"
    );
}

/// Owner 2026-11-30: the parent's own "one parent alone" in the cabinet is
/// refused as well while the other parent pays; it stands once the parent
/// who keeps the custody pays and receives the invoices.
#[tokio::test]
async fn cabinet_sole_custody_waits_while_the_other_parent_pays() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pm = app.staff("patient_manager");
    let (father, mother) = (Uuid::new_v4(), Uuid::new_v4());
    let lead = minor_lead(
        &app,
        json!([
            { "id": mother, "name": "Maria Becker", "relation": "mother",
              "email": address("maria.cabinet-sole") },
            { "id": father, "name": "Jonas Becker", "relation": "father",
              "email": address("jonas.cabinet-sole") }
        ]),
    )
    .await;
    let (_, login) = guardian_login(&app, lead, mother).await;
    give_inquiry_consent(router, lead, &login).await;
    let (status, body) = set_billing_role(router, &pm, lead, father, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let path = format!("/api/v1/me/lead-requests/{lead}/representation");
    let sole = Some(json!({ "custody": "sole_parent" }));

    let (status, body) = json_request(router, "POST", &path, &login, sole.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "custody_change_payer_role", "{body}");
    assert_eq!(body["contact_id"], json!(father), "{body}");
    let stored: Option<Option<String>> =
        sqlx::query_scalar("SELECT custody FROM lead_gwg_declarations WHERE lead_id = $1")
            .bind(lead)
            .fetch_optional(&app.suite.pool)
            .await
            .unwrap();
    assert_ne!(stored.flatten().as_deref(), Some("sole_parent"));

    let (status, body) = set_billing_role(router, &pm, lead, mother, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(router, "POST", &path, &login, sole).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Owner 2026-11-30: «Опекун» drops the second parent's place in the form
/// like «Один родитель» does, so it waits as well while that parent pays or
/// receives the invoices, by staff and in the cabinet. Nothing of a refused
/// change stays; once the roles moved, the change stands.
#[tokio::test]
async fn guardian_custody_waits_while_the_parent_who_loses_the_place_pays() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pool = &app.suite.pool;
    let pm = app.staff("patient_manager");
    let stored_custody = |lead: Uuid| async move {
        sqlx::query_scalar::<_, Option<String>>(
            "SELECT custody FROM lead_gwg_declarations WHERE lead_id = $1",
        )
        .bind(lead)
        .fetch_optional(pool)
        .await
        .unwrap()
        .flatten()
    };
    let guardian = Some(json!({ "custody": "guardian" }));

    // Staff: the father, second in the form, receives the invoices, then pays.
    let (father, mother) = (Uuid::new_v4(), Uuid::new_v4());
    let lead = minor_lead(
        &app,
        json!([
            { "id": mother, "name": "Maria Becker", "relation": "mother",
              "email": address("maria.staff-guardian") },
            { "id": father, "name": "Jonas Becker", "relation": "father",
              "email": address("jonas.staff-guardian") }
        ]),
    )
    .await;
    let path = format!("/api/v1/leads/{lead}/representation");
    let (status, body) = set_billing_role(router, &pm, lead, father, true, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(router, "POST", &path, &pm, guardian.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "custody_change_payer_role", "{body}");
    assert_eq!(body["contact_id"], json!(father), "{body}");
    assert_eq!(body["role"], "invoice_recipient", "{body}");
    assert_ne!(stored_custody(lead).await.as_deref(), Some("guardian"));
    let (status, body) = set_billing_role(router, &pm, lead, father, false, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(router, "POST", &path, &pm, guardian.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["role"], "payer", "{body}");
    assert_ne!(stored_custody(lead).await.as_deref(), Some("guardian"));
    // The mother keeps her place: she pays and receives the invoices.
    let (status, body) = set_billing_role(router, &pm, lead, mother, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(router, "POST", &path, &pm, guardian.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(stored_custody(lead).await.as_deref(), Some("guardian"));

    // Cabinet: the mother states «Опекун» while the father pays.
    let (father, mother) = (Uuid::new_v4(), Uuid::new_v4());
    let lead = minor_lead(
        &app,
        json!([
            { "id": mother, "name": "Maria Becker", "relation": "mother",
              "email": address("maria.cabinet-guardian") },
            { "id": father, "name": "Jonas Becker", "relation": "father",
              "email": address("jonas.cabinet-guardian") }
        ]),
    )
    .await;
    let (_, login) = guardian_login(&app, lead, mother).await;
    give_inquiry_consent(router, lead, &login).await;
    let (status, body) = set_billing_role(router, &pm, lead, father, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let path = format!("/api/v1/me/lead-requests/{lead}/representation");
    let (status, body) = json_request(router, "POST", &path, &login, guardian.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "custody_change_payer_role", "{body}");
    assert_eq!(body["contact_id"], json!(father), "{body}");
    assert_ne!(stored_custody(lead).await.as_deref(), Some("guardian"));
    let father_on_file: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM leads, jsonb_array_elements(trusted_contacts) contact
                        WHERE leads.id = $1 AND contact->>'id' = $2)",
    )
    .bind(lead)
    .bind(father.to_string())
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(father_on_file, "the refused change removes nobody");

    let (status, body) = set_billing_role(router, &pm, lead, mother, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(router, "POST", &path, &login, guardian).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(stored_custody(lead).await.as_deref(), Some("guardian"));
}

/// Owner 2026-11-30: under «Опекун» a contact marked or added as guardian
/// (Vormund) takes the parents' places in the form, so the contact save
/// waits like the custody change while the parent who loses the place pays
/// or receives the invoices: 409 `custody_change_payer_role`, nothing of the
/// save stays. Once the roles moved, the guardian is saved.
#[tokio::test]
async fn a_vormund_waits_while_the_parent_who_loses_the_place_pays() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pool = &app.suite.pool;
    let pm = app.staff("patient_manager");
    let (mother, father, vormund) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let lead = minor_lead(
        &app,
        json!([
            { "id": mother, "name": "Maria Becker", "relation": "mother",
              "email": address("maria.vormund-payer") },
            { "id": father, "name": "Jonas Becker", "relation": "father",
              "email": address("jonas.vormund-payer") }
        ]),
    )
    .await;
    // The mother, first in the form, pays and receives the invoices; she
    // keeps her place under «Опекун» while no guardian is on file.
    let (status, body) = set_billing_role(router, &pm, lead, mother, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        router,
        "POST",
        &format!("/api/v1/leads/{lead}/representation"),
        &pm,
        Some(json!({ "custody": "guardian" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let stored_contacts = || async move {
        sqlx::query_scalar::<_, Value>("SELECT trusted_contacts FROM leads WHERE id = $1")
            .bind(lead)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    let before = stored_contacts().await;
    let mut with_vormund = before.as_array().unwrap().clone();
    with_vormund.push(json!({
        "id": vormund, "name": "Greta Vormund", "relation": "guardian",
        "email": address("greta.vormund-payer"),
    }));
    let save = |contacts: Vec<Value>| {
        let pm = pm.clone();
        async move {
            json_request(
                router,
                "POST",
                &format!("/api/v1/leads/{lead}/update"),
                &pm,
                Some(json!({ "trusted_contacts": contacts })),
            )
            .await
        }
    };
    let updates_before = audit_contexts(pool, "update_lead", lead).await.len();
    let (status, body) = save(with_vormund.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "custody_change_payer_role", "{body}");
    assert_eq!(body["contact_id"], json!(mother), "{body}");
    assert_eq!(body["contact_name"], "Maria Becker", "{body}");
    assert_eq!(body["role"], "payer", "{body}");
    assert_eq!(
        stored_contacts().await,
        before,
        "the refused save stores nothing"
    );
    assert_eq!(
        audit_contexts(pool, "update_lead", lead).await.len(),
        updates_before
    );

    // Marking the father, who has no place under «Опекун», as guardian waits too.
    let mut father_marked = before.as_array().unwrap().clone();
    for contact in &mut father_marked {
        if contact["id"] == json!(father) {
            contact["relation"] = json!("guardian");
        }
    }
    let (status, body) = save(father_marked).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "custody_change_payer_role", "{body}");
    assert_eq!(stored_contacts().await, before);

    // A third party pays: the mother still receives the invoices.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("/api/v1/leads/{lead}/payer-declaration"),
        &pm,
        Some(json!({
            "payer_kind": "third_party",
            "acts_on_own_account": true,
            "source_of_funds": "business_income",
            "first_name": "Erika",
            "last_name": "Zahler",
            "date_of_birth": "1970-05-01",
            "street": "Ringstr. 9",
            "zip": "1010",
            "city": "Wien",
            "country": "at",
            "citizenships": ["AT"],
            "relationship": "Tante",
            "email": address("erika.zahler"),
            "payer_informed": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = save(with_vormund.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["role"], "invoice_recipient", "{body}");
    assert_eq!(body["contact_id"], json!(mother), "{body}");
    assert_eq!(stored_contacts().await, before);

    // The mother no longer receives the invoices: the guardian is saved.
    let (status, body) = set_billing_role(router, &pm, lead, mother, false, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = save(with_vormund).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        stored_contacts()
            .await
            .as_array()
            .unwrap()
            .iter()
            .any(|contact| contact["id"] == json!(vormund) && contact["relation"] == "guardian"),
        "the guardian is on file"
    );
}

/// Owner 2026-11-30: a staff contact save that removes the parent who pays
/// or receives the invoices, calls that parent no parent any more, or moves
/// that parent behind the other (who then keeps the place alone) waits like
/// a custody change: 409 `custody_change_payer_role`, nothing stored. Once
/// the roles moved, the same saves stand.
#[tokio::test]
async fn a_paying_parent_keeps_the_place_through_contact_saves() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let pool = &app.suite.pool;
    let pm = app.staff("patient_manager");
    let (mother, father) = (Uuid::new_v4(), Uuid::new_v4());
    let lead = minor_lead(
        &app,
        json!([
            { "id": mother, "name": "Maria Becker", "relation": "mother",
              "email": address("maria.contact-payer") },
            { "id": father, "name": "Jonas Becker", "relation": "father",
              "email": address("jonas.contact-payer") }
        ]),
    )
    .await;
    // «Один родитель»: the mother, first in the form, keeps the place alone,
    // and pays and receives the invoices.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("/api/v1/leads/{lead}/representation"),
        &pm,
        Some(json!({ "custody": "sole_parent" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = set_billing_role(router, &pm, lead, mother, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let stored_contacts = || async move {
        sqlx::query_scalar::<_, Value>("SELECT trusted_contacts FROM leads WHERE id = $1")
            .bind(lead)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    let save = |contacts: Vec<Value>| {
        let pm = pm.clone();
        async move {
            json_request(
                router,
                "POST",
                &format!("/api/v1/leads/{lead}/update"),
                &pm,
                Some(json!({ "trusted_contacts": contacts })),
            )
            .await
        }
    };
    let before = stored_contacts().await;
    let entries = before.as_array().unwrap().clone();
    let entry = |id: Uuid| {
        entries
            .iter()
            .find(|contact| contact["id"] == json!(id))
            .unwrap()
            .clone()
    };
    let removed = vec![entry(father)];
    let mut relabelled_mother = entry(mother);
    relabelled_mother["relation"] = json!("other");
    let relabelled = vec![relabelled_mother, entry(father)];
    let reordered = vec![entry(father), entry(mother)];
    let updates_before = audit_contexts(pool, "update_lead", lead).await.len();
    for (case, contacts) in [
        ("removed", removed),
        ("relabelled", relabelled),
        ("reordered", reordered.clone()),
    ] {
        let (status, body) = save(contacts).await;
        assert_eq!(status, StatusCode::CONFLICT, "{case}: {body}");
        assert_eq!(body["code"], "custody_change_payer_role", "{case}: {body}");
        assert_eq!(body["contact_id"], json!(mother), "{case}: {body}");
        assert_eq!(body["contact_name"], "Maria Becker", "{case}: {body}");
        assert_eq!(body["role"], "payer", "{case}: {body}");
        assert_eq!(stored_contacts().await, before, "{case}: nothing stored");
    }
    assert_eq!(
        audit_contexts(pool, "update_lead", lead).await.len(),
        updates_before
    );

    // A third party pays: the mother still receives the invoices.
    let (status, body) = json_request(
        router,
        "POST",
        &format!("/api/v1/leads/{lead}/payer-declaration"),
        &pm,
        Some(json!({
            "payer_kind": "third_party",
            "acts_on_own_account": true,
            "source_of_funds": "business_income",
            "first_name": "Erika",
            "last_name": "Zahler",
            "date_of_birth": "1970-05-01",
            "street": "Ringstr. 9",
            "zip": "1010",
            "city": "Wien",
            "country": "at",
            "citizenships": ["AT"],
            "relationship": "Tante",
            "email": address("erika.contact-payer"),
            "payer_informed": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = save(reordered.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["role"], "invoice_recipient", "{body}");
    assert_eq!(stored_contacts().await, before);

    // The mother holds no role any more: the father takes her place.
    let (status, body) = set_billing_role(router, &pm, lead, mother, false, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = save(reordered).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let first: Value = stored_contacts().await.as_array().unwrap()[0].clone();
    assert_eq!(first["id"], json!(father), "the father comes first");
}

/// QA 2026-11-03, F2: a parent's cabinet tab read while that parent received
/// the invoices; staff then named the other parent. The tab's next save is
/// refused, never written onto the other parent's recipient row.
#[tokio::test]
async fn a_stale_cabinet_tab_never_writes_onto_the_other_parents_recipient() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let staff = app.staff("patient_manager");
    let mother = Uuid::new_v4();
    let father = Uuid::new_v4();
    let lead = minor_lead(
        &app,
        json!([
            { "id": mother, "name": "Anna Muster", "relation": "mother",
              "email": address("anna.stale-tab") },
            { "id": father, "name": "Ben Muster", "relation": "father",
              "email": address("ben.stale-tab") }
        ]),
    )
    .await;
    let (_, login) = guardian_login(&app, lead, mother).await;
    give_inquiry_consent(router, lead, &login).await;
    let (status, body) = set_billing_role(router, &staff, lead, mother, true, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let billing = format!("/api/v1/me/lead-requests/{lead}/billing");
    let shows_mother = json!({ "invoice_recipient": "self", "representative_id": mother });

    let (status, body) = json_request(
        router,
        "POST",
        &billing,
        &login,
        Some(json!({ "recipient_email": address("anna.rechnung"), "recipient_expected": shows_mother })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = set_billing_role(router, &staff, lead, father, true, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        router,
        "POST",
        &billing,
        &login,
        Some(
            json!({ "recipient_email": address("anna.stale"), "recipient_expected": shows_mother }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "recipient_changed", "{body}");
    let stored: (Option<Uuid>, Option<String>) = sqlx::query_as(
        "SELECT representative_contact_id, email FROM lead_invoice_recipients WHERE lead_id = $1",
    )
    .bind(lead)
    .fetch_one(&app.suite.pool)
    .await
    .unwrap();
    assert_eq!(stored.0, Some(father));
    assert_ne!(stored.1, Some(address("anna.stale")));

    // Naming the recipient anew is a choice, not a stale tab.
    let (status, body) = json_request(
        router,
        "POST",
        &billing,
        &login,
        Some(json!({ "recipient_representative_id": mother, "recipient_expected": shows_mother })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// The staff warning of a lead: an identity copy whose data nobody entered.
async fn identity_data_missing(app: &TestApp, lead_id: Uuid) -> bool {
    let (status, list) = json_request(
        &app.suite.app,
        "GET",
        "/api/v1/leads",
        &app.staff("patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let item = list
        .as_array()
        .expect("leads list array")
        .iter()
        .find(|item| item["id"] == json!(lead_id))
        .cloned()
        .expect("the lead in the list");
    item["identity_data_missing"] == json!(true)
}

/// Owner 2026-11-21: the client uploads a representative's identity copy
/// only; its data are staff's. Nothing in the cabinet waits for them, staff
/// are told and enter them in the wizard.
#[tokio::test]
async fn a_representatives_copy_alone_completes_the_cabinet_and_staff_enter_its_data() {
    let Some(app) = test_app().await else { return };
    let router = &app.suite.app;
    let (lead_id, patient) = adult_lead(&app, json!([])).await;
    let request = format!("/api/v1/me/lead-requests/{lead_id}");
    let agent = Uuid::new_v4();
    let agent_path = format!("{request}/representatives/{agent}");
    let (status, body) = json_request(
        router,
        "POST",
        &format!("{request}/representation"),
        &patient,
        Some(json!({ "has_representative": true, "under_guardianship": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        router,
        "POST",
        &agent_path,
        &patient,
        Some(complete_adult_person("authorised_representative")),
    )
    .await;
    // The first save creates the person.
    assert_eq!(status, StatusCode::CREATED, "{body}");
    answer_pep(router, &agent_path, &patient).await;
    give_inquiry_consent(router, lead_id, &patient).await;
    for (kind, file_name) in [
        ("identity-document", "ausweis.pdf"),
        ("authority-document", "vollmacht.pdf"),
    ] {
        let (status, body) = upload_file(
            router,
            &format!("{agent_path}/{kind}"),
            &patient,
            file_name,
            "application/pdf",
            PDF,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    let (_, body) = json_request(router, "GET", &request, &patient, None).await;
    // The copy without its data completes the representative in the cabinet.
    assert_eq!(
        missing_representation(&body),
        Vec::<String>::new(),
        "{body}"
    );
    assert!(
        missing(&body)
            .iter()
            .all(|key| !key.starts_with("agent_id_") || key == "agent_id_upload"),
        "{body}"
    );
    let person = representative(&body, agent);
    assert!(person["id_document_number"].is_null(), "{person}");

    // Staff see that the data are missing and enter them in the wizard.
    assert!(identity_data_missing(&app, lead_id).await);
    let (status, data) = json_request(
        router,
        "PUT",
        &format!("/api/v1/leads/{lead_id}/representatives/{agent}/identity-document-data"),
        &app.staff("patient_manager"),
        Some(json!({
            "id_document_type": "passport",
            "id_document_number": "C01X00T47",
            "id_issuing_authority": "Stadt München",
            "id_issuing_country": "DE",
            "id_valid_until": "2099-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{data}");
    assert!(!identity_data_missing(&app, lead_id).await);
}
