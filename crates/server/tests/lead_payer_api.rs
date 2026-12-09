//! Integration tests for the payer declaration of a lead ("Кто платит"),
//! several citizenships per person and the agency signature gate.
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

struct TestApp {
    suite: support::TestSuiteContext,
    users: Vec<(&'static str, Uuid)>,
}

impl TestApp {
    fn bearer(&self, role: &str) -> String {
        let (_, user_id) = self
            .users
            .iter()
            .find(|(name, _)| *name == role)
            .unwrap_or_else(|| panic!("unexpected test role: {role}"));
        let token = jwt::issue_access_token(TEST_SECRET, *user_id, role, Uuid::new_v4()).unwrap();
        format!("Bearer {token}")
    }

    fn pool(&self) -> &PgPool {
        &self.suite.pool
    }
}

async fn test_app() -> Option<TestApp> {
    let suite = support::suite_context(TEST_SECRET).await?;
    let mut users = Vec::new();
    for role in ["sales", "patient_manager", "ceo", "concierge", "billing"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (email, password_hash, name, role) VALUES ($1, 'x', $2, $3) RETURNING id",
        )
        .bind(format!("payer-{role}-{}@example.com", Uuid::new_v4().simple()))
        .bind(format!("{role} payer test"))
        .bind(role)
        .fetch_one(&suite.pool)
        .await
        .unwrap();
        users.push((role, id));
    }
    Some(TestApp { suite, users })
}

async fn json_request(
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
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(body)
        .unwrap();
    let response = app.suite.app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn seed_lead(pool: &PgPool) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, phone, date_of_birth, legal_sex,
                              street_address, city, zip_code, country, qualification_status,
                              compliance_status, intake_source)
           VALUES ('Mira', 'Beispiel', $1, '+4915100000000', DATE '1985-02-03', 'female',
                   'Teststr. 5', 'Berlin', '10115', 'DE', 'qualified', 'signed', 'staff_wizard')
           RETURNING id"#,
    )
    .bind(format!(
        "payer-lead-{}@example.com",
        Uuid::new_v4().simple()
    ))
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A lead's framework contract (sent) and its order, both still unsigned. The
/// patient manager prepared the order, so it is that manager's own (a patient
/// manager opens only its own lead-stage orders, QA T2-39).
async fn seed_lead_order(app: &TestApp, lead_id: Uuid) -> (Uuid, Uuid) {
    let pool = app.pool();
    let tag = Uuid::new_v4().simple().to_string();
    let (_, manager_id) = app
        .users
        .iter()
        .find(|(role, _)| *role == "patient_manager")
        .copied()
        .expect("patient manager test user");
    let contract_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO framework_contracts (lead_id, contract_number, status, created_by)
           VALUES ($1, $2, 'sent', $3) RETURNING id"#,
    )
    .bind(lead_id)
    .bind(format!("FC-PAYER-{tag}"))
    .bind(app.suite.admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, contract_id, source_lead_id, total_estimated, created_by)
           VALUES ($1, $2, $3, 119, $4) RETURNING id"#,
    )
    .bind(format!("A-PAYER-{tag}"))
    .bind(contract_id)
    .bind(lead_id)
    .bind(manager_id)
    .fetch_one(pool)
    .await
    .unwrap();
    (contract_id, order_id)
}

fn third_party_payer() -> Value {
    json!({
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
        "citizenships": ["AT", "de"],
        "relationship": "Tante",
        "email": "erika.zahler@example.org",
        "payer_informed": true
    })
}

fn has_reason(lead: &Value, reason: &str) -> bool {
    lead["readiness"]["blocking_reasons"]
        .as_array()
        .is_some_and(|reasons| reasons.iter().any(|value| value == reason))
}

#[tokio::test]
async fn payer_declaration_access_validation_and_audit() {
    let Some(app) = test_app().await else { return };
    let lead_id = seed_lead(app.pool()).await;
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");

    for role in ["concierge", "billing"] {
        let (status, _) = json_request(&app, "GET", &path, &app.bearer(role), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role} must not read");
    }
    let (status, _) = json_request(
        &app,
        "POST",
        &path,
        &app.bearer("concierge"),
        Some(json!({"payer_kind": "self"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let sales = app.bearer("sales");
    let (status, empty) = json_request(&app, "GET", &path, &sales, None).await;
    assert_eq!(status, StatusCode::OK, "{empty}");
    assert!(empty["declaration"].is_null());
    assert_eq!(
        empty["status"]["missing"],
        json!(["payer_declaration_missing"])
    );
    let (_, lead) = json_request(
        &app,
        "GET",
        &format!("/api/v1/leads/{lead_id}"),
        &sales,
        None,
    )
    .await;
    assert!(has_reason(&lead, "Payer declaration is missing"), "{lead}");

    for (body, code) in [
        (json!({"payer_kind": "someone"}), "payer_kind_invalid"),
        (
            json!({"payer_kind": "self", "source_of_funds": "lottery"}),
            "source_of_funds_invalid",
        ),
        (
            json!({"payer_kind": "third_party", "country": "Austria"}),
            "payer_country_invalid",
        ),
        (
            json!({"payer_kind": "third_party", "citizenships": ["XX"]}),
            "payer_citizenships_invalid",
        ),
    ] {
        let (status, error) = json_request(&app, "POST", &path, &sales, Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
        assert_eq!(error["error"], code);
    }

    // An incomplete third-party payer may be saved; the status says what is missing.
    let (status, saved) = json_request(
        &app,
        "POST",
        &path,
        &sales,
        Some(json!({"payer_kind": "third_party", "first_name": "Erika", "source_of_funds": "savings"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["status"]["missing"],
        json!([
            "payer_identity_incomplete",
            "payer_not_informed",
            "cost_assumption_missing"
        ])
    );
    // Without the key nobody answered the own-account question: the stored
    // value is only the default (QA 2026-10-10: no pre-ticked "yes").
    assert_eq!(saved["declaration"]["acts_on_own_account"], true, "{saved}");
    assert_eq!(
        saved["declaration"]["own_account_answered"], false,
        "{saved}"
    );
    // Staff answer it: the answer is recorded.
    let (status, saved) = json_request(
        &app,
        "POST",
        &path,
        &sales,
        Some(
            json!({"payer_kind": "third_party", "first_name": "Erika", "source_of_funds": "savings",
                    "acts_on_own_account": true}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["declaration"]["own_account_answered"], true,
        "{saved}"
    );

    // Not on own account: the beneficial owner must be named.
    let (status, saved) = json_request(
        &app,
        "POST",
        &path,
        &sales,
        Some(
            json!({"payer_kind": "self", "acts_on_own_account": false, "source_of_funds": "other",
                    "source_of_funds_description": "Stipendium"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["status"]["missing"],
        json!(["payer_beneficial_owner_missing"])
    );
    assert!(
        saved["declaration"]["first_name"].is_null(),
        "third-party data dropped"
    );

    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'update_lead_payer_declaration' AND entity_id = $1",
    )
    .bind(lead_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert_eq!(
        audited, 3,
        "every saved change is audited in its transaction"
    );
}

#[tokio::test]
async fn third_party_payer_pays_the_order_and_gmed_signs_last() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let (contract_id, order_id) = seed_lead_order(&app, lead_id).await;
    let pm = app.bearer("patient_manager");
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let commercial = format!("/api/v1/orders/{order_id}/commercial-basis");

    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(third_party_payer())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["declaration"]["country"], "AT");
    assert_eq!(saved["declaration"]["citizenships"], json!(["AT", "DE"]));
    assert!(saved["declaration"]["payer_informed_at"].is_string());
    assert_eq!(
        saved["status"]["missing"],
        json!(["cost_assumption_missing"])
    );
    // A third party without a cabinet login is contacted only with the
    // lead's consent (QA 2026-10-06).
    assert_eq!(saved["status"]["contact_consent_required"], true, "{saved}");
    assert_eq!(
        saved["declaration"]["contact_consent_required"], true,
        "{saved}"
    );

    // The third party became the payer of the lead's order (existing payer model).
    let payer: (Option<String>, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT payer_contact_name, payer_role, payer_address_country FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        payer,
        (
            Some("Erika Zahler".into()),
            Some("cost_bearer".into()),
            Some("AT".into())
        )
    );

    // GMED may not confirm before the client and the payer.
    let (status, blocked) = json_request(
        &app,
        "POST",
        &commercial,
        &pm,
        Some(json!({"signed_agency": true})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["error"], "payer_gate_blocked");
    assert_eq!(
        blocked["reasons"],
        json!(["client_order_signature_missing", "cost_assumption_missing"])
    );
    // The client's signature comes only from the signed order document (owner
    // decision 2026-10-12), never from the flag.
    let (status, refused) = json_request(
        &app,
        "POST",
        &commercial,
        &pm,
        Some(json!({"signed_patient": true})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "order_signature_evidence_required");
    sqlx::query("UPDATE orders SET signed_patient = true, signed_patient_at = now() WHERE id = $1")
        .bind(order_id)
        .execute(pool)
        .await
        .unwrap();
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/status"),
        &pm,
        Some(json!({"status": "signed"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "contract waits for the payer too"
    );

    // The Kostenübernahmeerklärung of the lead names the order and the payer.
    // The payer receives the cost estimate only with the patient's consent.
    sqlx::query(
        "UPDATE lead_payer_declarations SET cost_estimate_consent_at = now() WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &app.bearer("ceo"),
        Some(json!({
            "template_id": "cost_coverage_declaration",
            "lead_id": lead_id,
            "order_id": order_id,
            "language": "de",
            "status": "active"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let document_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();
    let marker: Option<String> = sqlx::query_scalar(
        "SELECT generated_bindings ->> '_payer_identity_version' FROM documents WHERE id = $1",
    )
    .bind(document_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(marker.is_some(), "the document records the payer it names");
    // The e-signature composer suggests the declared payer as `payer` signer.
    let (status, candidates) = json_request(
        &app,
        "GET",
        &format!("/api/v1/signature-packages/candidates?document_id={document_id}"),
        &pm,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{candidates}");
    assert!(
        candidates["suggested_signers"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |signer| signer["role"] == "payer" && signer["email"] == "erika.zahler@example.org"
            ),
        "{candidates}"
    );

    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert!(
        has_reason(&lead, "Cost assumption declaration is not signed"),
        "{lead}"
    );
    let (status, blocked) = json_request(
        &app,
        "POST",
        &commercial,
        &pm,
        Some(json!({"signed_agency": true})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["reasons"], json!(["cost_assumption_unsigned"]));

    // Owner decision 2026-10-11: the generated declaration is signed only
    // with proof, never by one click; the scan of the signed copy is it.
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/mark-signed"),
        &pm,
        Some(json!({"compliance_kind": "cost_coverage_declaration"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "signature_evidence_required");
    let (status, marked) =
        support::paper_signature(&app.suite.app, &pm, &document_id.to_string()).await;
    assert_eq!(status, StatusCode::OK, "{marked}");
    assert_eq!(marked["compliance_kind"], "cost_coverage_declaration");

    let (status, confirmed) = json_request(
        &app,
        "POST",
        &commercial,
        &pm,
        Some(json!({"signed_agency": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{confirmed}");
    assert_eq!(confirmed["signed_agency"], true);
    // "Signed" only with the contract's signed document (owner decision 2026-10-11).
    let contract_creator: Uuid =
        sqlx::query_scalar("SELECT created_by FROM framework_contracts WHERE id = $1")
            .bind(contract_id)
            .fetch_one(app.pool())
            .await
            .unwrap();
    support::seed_signed_framework_contract_document(
        app.pool(),
        None,
        Some(lead_id),
        contract_creator,
    )
    .await;
    let (status, contract) = json_request(
        &app,
        "POST",
        &format!("/api/v1/framework-contracts/{contract_id}/status"),
        &pm,
        Some(json!({"status": "signed"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{contract}");

    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert!(!has_reason(&lead, "Payer declaration is missing"), "{lead}");
    assert!(
        !has_reason(&lead, "Cost assumption declaration is not signed"),
        "{lead}"
    );

    // Another payer: the signed declaration names someone else now.
    let mut other = third_party_payer();
    other["last_name"] = json!("Anders");
    let (status, changed) = json_request(&app, "POST", &path, &pm, Some(other)).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(
        changed["status"]["missing"],
        json!(["cost_assumption_outdated"])
    );

    // The patient pays after all: the cost bearer is removed from the order.
    let (status, own) = json_request(
        &app,
        "POST",
        &path,
        &pm,
        Some(json!({"payer_kind": "self", "source_of_funds": "employment"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    assert_eq!(own["status"]["complete"], true);
    let role: Option<String> = sqlx::query_scalar("SELECT payer_role FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(pool)
        .await
        .unwrap();
    assert!(role.is_none());
    let payer_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'set_order_payer' AND entity_id = $1
           AND context->>'source' = 'lead_payer_declaration'",
    )
    .bind(order_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(payer_audits, 3);
}

/// `GET /leads/{id}/enhanced-check` as the patient manager.
async fn enhanced_check(app: &TestApp, lead_id: Uuid) -> Value {
    let (status, check) = json_request(
        app,
        "GET",
        &format!("/api/v1/leads/{lead_id}/enhanced-check"),
        &app.bearer("patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{check}");
    check
}

#[tokio::test]
async fn payer_and_citizenship_countries_count_for_the_aml_risk() {
    let Some(app) = test_app().await else { return };
    let lead_id = seed_lead(app.pool()).await;
    let pm = app.bearer("patient_manager");
    let edd_passed = |lead: &Value| {
        lead["readiness"]["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["key"] == "enhanced_due_diligence_document_generated")
            .map(|check| check["passed"] == true)
            .unwrap()
    };
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert!(edd_passed(&lead), "{lead}");
    assert_eq!(
        enhanced_check(&app, lead_id).await,
        json!({ "required": false, "reasons": [], "countries": [] })
    );
    // The readers of the payer declaration only; an unknown lead is 404.
    for role in ["concierge", "billing"] {
        let (status, _) = json_request(
            &app,
            "GET",
            &format!("/api/v1/leads/{lead_id}/enhanced-check"),
            &app.bearer(role),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}");
    }
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/leads/{}/enhanced-check", Uuid::new_v4()),
        &app.bearer("sales"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Owner rule 2026-10-07: a Russian citizenship (the longer high-risk
    // list) and staff's PEP answers are information only.
    let (status, updated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/update"),
        &pm,
        Some(json!({"citizenships": ["de", "RU"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    sqlx::query(
        r#"UPDATE leads
           SET wizard_state = wizard_state
               || '{"aml_enhanced_due_diligence": {"pepContractPartner": true, "pepBeneficialOwner": true}}'::jsonb
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert!(edd_passed(&lead), "{lead}");
    assert_eq!(enhanced_check(&app, lead_id).await["required"], false);

    // A second citizenship on the black list requires enhanced due diligence.
    let (status, updated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/update"),
        &pm,
        Some(json!({"citizenships": ["de", "IR"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert_eq!(lead["citizenships"], json!(["DE", "IR"]));
    // `citizenships` is the one source: no legacy registration country.
    assert!(
        lead["wizard_state"].get("registration_country").is_none(),
        "{lead}"
    );
    assert!(!edd_passed(&lead), "{lead}");
    assert_eq!(
        enhanced_check(&app, lead_id).await,
        json!({
            "required": true,
            "reasons": ["patient_citizenship_blacklist"],
            "countries": ["IR"],
        })
    );

    // Back to a low-risk citizenship, but the third-party payer lives in Iran.
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/update"),
        &pm,
        Some(json!({"citizenships": ["DE"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert!(edd_passed(&lead), "{lead}");
    let mut payer = third_party_payer();
    payer["country"] = json!("IR");
    let (status, saved) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/payer-declaration"),
        &pm,
        Some(payer),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["status"]["aml_countries"], json!(["DE", "IR", "AT"]));
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert!(!edd_passed(&lead), "{lead}");
    assert_eq!(
        enhanced_check(&app, lead_id).await["reasons"],
        json!(["payer_residence_blacklist"])
    );

    // The payer in Russia: information only again.
    let mut payer = third_party_payer();
    payer["country"] = json!("RU");
    let (status, saved) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/payer-declaration"),
        &pm,
        Some(payer),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert!(edd_passed(&lead), "{lead}");
    assert_eq!(enhanced_check(&app, lead_id).await["required"], false);

    // The patient's residence, or the habitual residence stated in the
    // cabinet, on the black list.
    sqlx::query("UPDATE leads SET country = 'KP' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    assert_eq!(
        enhanced_check(&app, lead_id).await,
        json!({
            "required": true,
            "reasons": ["patient_residence_blacklist"],
            "countries": ["KP"],
        })
    );
    sqlx::query("UPDATE leads SET country = 'DE' WHERE id = $1")
        .bind(lead_id)
        .execute(app.pool())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO lead_gwg_declarations (lead_id, habitual_residence_country) VALUES ($1, 'MM')",
    )
    .bind(lead_id)
    .execute(app.pool())
    .await
    .unwrap();
    assert_eq!(
        enhanced_check(&app, lead_id).await["reasons"],
        json!(["patient_residence_blacklist"])
    );
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert!(!edd_passed(&lead), "{lead}");

    let (status, error) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/update"),
        &pm,
        Some(json!({"citizenships": ["Germany"]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
}

#[tokio::test]
async fn new_lead_and_patient_card_keep_several_citizenships() {
    let Some(app) = test_app().await else { return };
    let pm = app.bearer("patient_manager");
    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/leads",
        &pm,
        Some(json!({
            "first_name": "Lev",
            "last_name": "Mehrfach",
            "email": format!("lev-{}@example.com", Uuid::new_v4().simple()),
            "citizenships": ["ua", "PL", "UA"],
            "creation_key": Uuid::new_v4(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id = created["id"].as_str().unwrap().to_string();
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert_eq!(lead["citizenships"], json!(["UA", "PL"]));
    assert!(
        lead["wizard_state"].get("registration_country").is_none(),
        "{lead}"
    );
    let (status, list) = json_request(&app, "GET", "/api/v1/leads", &pm, None).await;
    assert_eq!(status, StatusCode::OK);
    let listed = list
        .as_array()
        .or_else(|| list["items"].as_array())
        .unwrap()
        .iter()
        .find(|item| item["id"] == lead_id.as_str())
        .cloned()
        .unwrap();
    assert_eq!(listed["citizenships"], json!(["UA", "PL"]));

    let (status, error) = json_request(
        &app,
        "POST",
        "/api/v1/leads",
        &pm,
        Some(json!({
            "first_name": "Bad",
            "last_name": "Code",
            "email": format!("bad-{}@example.com", Uuid::new_v4().simple()),
            "citizenships": ["XX"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");

    // The patient card edits several citizenships; nationality keeps the first.
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, nationality, created_by)
           VALUES ($1, 'Pia', 'Karte', DATE '1980-01-01', 'female', 'German', $2) RETURNING id"#,
    )
    .bind(format!("P-CIT-{}", Uuid::new_v4().simple()))
    .bind(app.suite.admin_id)
    .fetch_one(app.pool())
    .await
    .unwrap();
    let ceo = app.bearer("ceo");
    let (status, updated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &ceo,
        Some(json!({"citizenships": ["ch", "DE"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["citizenships"], json!(["CH", "DE"]));
    assert_eq!(detail["nationality"], "CH");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &ceo,
        Some(json!({"citizenships": ["Schweiz"]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn the_gwg_identification_sheet_is_filled_from_the_lead_and_its_payer() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let ceo = app.bearer("ceo");
    let generate = |subject: Option<&str>| {
        let mut body = json!({
            "template_id": "gwg_identification",
            "lead_id": lead_id,
            "language": "de",
            "status": "active"
        });
        if let Some(subject) = subject {
            body["bindings"] = json!({ "gwg_identification": { "subject": subject } });
        }
        body
    };

    // Sales may work the lead but does not create its legal documents.
    let (status, _) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &app.bearer("sales"),
        Some(generate(None)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The patient's sheet needs nothing typed: it is read from the lead.
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &ceo,
        Some(generate(None)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let document_id = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();
    let (template, art, lead): (Option<String>, String, Option<Uuid>) =
        sqlx::query_as("SELECT generated_template_id, art, lead_id FROM documents WHERE id = $1")
            .bind(document_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(template.as_deref(), Some("gwg_identification"));
    assert_eq!(art, "gwg_identification");
    assert_eq!(lead, Some(lead_id));

    // The lead's own statements from the cabinet (place of birth, identity
    // document, the legal questions) are read into the sheet as well.
    sqlx::query(
        r#"INSERT INTO lead_gwg_declarations (
               lead_id, birth_place, birth_country, id_document_type, id_document_number,
               id_issuing_authority, id_issuing_country, id_issued_on, id_valid_until,
               pep_self, pep_related, pep_related_details, high_risk_country, sanctions_links)
           VALUES ($1, 'Kyiv', 'UA', 'passport', 'AB123456', 'Stadt Kyiv', 'UA',
                   DATE '2021-02-01', DATE '2031-02-01', false, true, 'Bruder, Minister',
                   false, false)"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (status, regenerated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &ceo,
        Some(generate(None)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{regenerated}");

    // Without a third-party payer there is no payer sheet.
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &ceo,
        Some(generate(Some("payer"))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/payer-declaration"),
        &ceo,
        Some(third_party_payer()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &ceo,
        Some(generate(Some("payer"))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let payer_document = Uuid::parse_str(generated["id"].as_str().unwrap()).unwrap();
    assert_ne!(payer_document, document_id);
}

/// A company as the payer. The body still carries a person, as a form does
/// after the payer type was switched.
fn organisation_payer() -> Value {
    json!({
        "payer_kind": "third_party",
        "payer_type": "company",
        "organisation_name": " Beispiel GmbH ",
        "acts_on_own_account": true,
        "source_of_funds": "business_income",
        "first_name": "Erika",
        "last_name": "Zahler",
        "date_of_birth": "1970-05-01",
        "place_of_birth": "Wien",
        "citizenships": ["AT"],
        "street": "Ringstr. 9",
        "zip": "1010",
        "city": "Wien",
        "country": "at",
        "relationship_kind": "employer",
        "relationship": "Arbeitgeberin",
        "email": "kosten@example.org",
        "payer_informed": true
    })
}

/// Name, role, country and relationship of the payer on an order.
async fn order_payer(
    pool: &PgPool,
    order_id: Uuid,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    sqlx::query_as(
        "SELECT payer_contact_name, payer_role, payer_address_country, payer_contact_relationship
         FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn an_organisation_pays_under_its_name_and_staff_keep_what_their_form_leaves_out() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let (_, order_id) = seed_lead_order(&app, lead_id).await;
    let pm = app.bearer("patient_manager");
    let ceo = app.bearer("ceo");
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let generate = |template: &str, subject: Option<&str>| {
        let mut body = json!({
            "template_id": template,
            "lead_id": lead_id,
            "language": "de",
            "status": "active"
        });
        if template == "cost_coverage_declaration" {
            body["order_id"] = json!(order_id);
        }
        if let Some(subject) = subject {
            body["bindings"] = json!({ "gwg_identification": { "subject": subject } });
        }
        body
    };

    for (key, value, code) in [
        ("payer_type", "club", "payer_type_invalid"),
        (
            "relationship_kind",
            "neighbour",
            "payer_relationship_kind_invalid",
        ),
    ] {
        let mut body = organisation_payer();
        body[key] = json!(value);
        let (status, error) = json_request(&app, "POST", &path, &pm, Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
        assert_eq!(error["error"], code);
    }
    // Only the lead agrees in the cabinet that GMED contacts the payer.
    let mut body = organisation_payer();
    body["contact_consent_at"] = json!("2026-10-05T09:20:00Z");
    let (status, _) = json_request(&app, "POST", &path, &pm, Some(body)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // A company is named by its name and its seat; nothing of a natural
    // person is kept, and the words of the relationship belong to "other".
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(organisation_payer())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let declaration = &saved["declaration"];
    assert_eq!(declaration["payer_type"], "company", "{saved}");
    assert_eq!(declaration["organisation_name"], "Beispiel GmbH", "{saved}");
    assert_eq!(declaration["relationship_kind"], "employer", "{saved}");
    for key in [
        "first_name",
        "last_name",
        "date_of_birth",
        "place_of_birth",
        "relationship",
        "contact_consent_at",
    ] {
        assert!(declaration[key].is_null(), "{key}: {saved}");
    }
    assert_eq!(declaration["citizenships"], json!([]), "{saved}");
    assert_eq!(declaration["country"], "AT", "{saved}");
    assert!(declaration["payer_informed_at"].is_string(), "{saved}");
    assert_eq!(
        saved["status"]["missing"],
        json!(["cost_assumption_missing"]),
        "name and seat complete the identity of an organisation"
    );
    assert_eq!(saved["status"]["aml_countries"], json!(["AT"]), "{saved}");
    let person: (Option<String>, Option<String>, Vec<String>) = sqlx::query_as(
        "SELECT first_name, last_name, citizenships FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(person, (None, None, Vec::new()));

    // The organisation is the payer of the lead's order, under its name.
    assert_eq!(
        order_payer(pool, order_id).await,
        (
            Some("Beispiel GmbH".into()),
            Some("cost_bearer".into()),
            Some("AT".into()),
            Some("Arbeitgeber".into())
        )
    );

    // The Kostenübernahmeerklärung names it without a date of birth.
    // The payer receives the cost estimate only with the patient's consent.
    sqlx::query(
        "UPDATE lead_payer_declarations SET cost_estimate_consent_at = now() WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &ceo,
        Some(generate("cost_coverage_declaration", None)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let (_, current) = json_request(&app, "GET", &path, &pm, None).await;
    assert_eq!(
        current["status"]["missing"],
        json!(["cost_assumption_unsigned"]),
        "{current}"
    );

    // The company gets the sheet for legal entities (owner decision
    // 2026-10-22): same template and numbering, named after the company and
    // recorded with its form. The payer has not answered on the own link yet:
    // the sheet is made, its signature cannot be confirmed.
    let (status, legal_entity) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &ceo,
        Some(generate("gwg_identification", Some("payer"))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{legal_entity}");
    let legal_entity_id = Uuid::parse_str(legal_entity["id"].as_str().unwrap()).unwrap();
    let (template, auto_name, number, bindings): (
        Option<String>,
        String,
        Option<String>,
        Option<Value>,
    ) = sqlx::query_as(
        "SELECT generated_template_id, auto_name, document_number, generated_bindings
         FROM documents WHERE id = $1",
    )
    .bind(legal_entity_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(template.as_deref(), Some("gwg_identification"));
    assert!(
        auto_name.starts_with("Dokumentationsbogen juristische Personen · Beispiel GmbH · "),
        "{auto_name}"
    );
    assert!(
        number
            .as_deref()
            .is_some_and(|number| number.starts_with("GWG-")),
        "{number:?}"
    );
    let bindings = bindings.unwrap_or_default();
    assert_eq!(
        bindings["gwg_identification"]["subject"], "payer",
        "{bindings}"
    );
    assert_eq!(
        bindings["gwg_identification"]["form"], "legal_entity",
        "{bindings}"
    );
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{legal_entity_id}/mark-signed"),
        &ceo,
        Some(json!({ "compliance_kind": "other" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["code"], "payer_details_incomplete", "{refused}");
    assert_eq!(refused["scope"], "payer", "{refused}");
    let missing = refused["missing"].as_array().cloned().unwrap_or_default();
    for key in [
        "payer_statement_not_submitted",
        "payer_legal_form",
        "payer_representative_name",
        "payer_id_document_number",
        "payer_id_upload",
        "payer_beneficial_owners",
        "payer_payment_reason",
        "payer_pep",
        "payer_sanctions_links",
    ] {
        assert!(missing.contains(&json!(key)), "{key}: {refused}");
    }
    // Name and seat are known from the declaration.
    for key in ["payer_organisation_name", "payer_seat_address"] {
        assert!(!missing.contains(&json!(key)), "{key}: {refused}");
    }
    let signed: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT signed_at FROM documents WHERE id = $1")
            .bind(legal_entity_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(signed.is_none());

    // The patient's own sheet as before.
    let (status, sheet) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &ceo,
        Some(generate("gwg_identification", None)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sheet}");

    // The staff form of an older client sends none of the new keys: the
    // type, the name and the relationship stay.
    let mut older_form = organisation_payer();
    for key in ["payer_type", "organisation_name", "relationship_kind"] {
        older_form.as_object_mut().unwrap().remove(key);
    }
    older_form["street"] = json!("Ringstr. 11");
    let (status, kept) = json_request(&app, "POST", &path, &pm, Some(older_form)).await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    let declaration = &kept["declaration"];
    assert_eq!(declaration["payer_type"], "company", "{kept}");
    assert_eq!(declaration["organisation_name"], "Beispiel GmbH", "{kept}");
    assert_eq!(declaration["relationship_kind"], "employer", "{kept}");
    assert_eq!(declaration["street"], "Ringstr. 11", "{kept}");
    assert!(declaration["first_name"].is_null(), "{kept}");
    assert_eq!(
        kept["status"]["missing"],
        json!(["cost_assumption_outdated"]),
        "another seat: the generated declaration names another payer"
    );

    // Another name is another payer, on the order as well.
    let mut renamed = organisation_payer();
    renamed["organisation_name"] = json!("Beispiel Holding GmbH");
    renamed["payer_type"] = json!("organisation");
    let (status, changed) = json_request(&app, "POST", &path, &pm, Some(renamed)).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(
        changed["declaration"]["payer_type"], "organisation",
        "{changed}"
    );
    assert_eq!(
        order_payer(pool, order_id).await.0.as_deref(),
        Some("Beispiel Holding GmbH")
    );

    // A person after all: the name of the organisation goes, the person's
    // data count again, and the payer gets an identification sheet.
    let mut person = organisation_payer();
    person["payer_type"] = json!("person");
    let (status, changed) = json_request(&app, "POST", &path, &pm, Some(person)).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let declaration = &changed["declaration"];
    assert_eq!(declaration["payer_type"], "person", "{changed}");
    assert!(declaration["organisation_name"].is_null(), "{changed}");
    assert_eq!(declaration["first_name"], "Erika", "{changed}");
    assert_eq!(declaration["citizenships"], json!(["AT"]), "{changed}");
    assert_eq!(
        order_payer(pool, order_id).await.0.as_deref(),
        Some("Erika Zahler")
    );
    let (status, sheet) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &ceo,
        Some(generate("gwg_identification", Some("payer"))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sheet}");

    // The patient pays: nothing of the third party stays.
    let (status, own) = json_request(
        &app,
        "POST",
        &path,
        &pm,
        Some(json!({"payer_kind": "self", "source_of_funds": "employment"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    let cleared: (Option<String>, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT payer_type, organisation_name, relationship_kind
         FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(cleared, (None, None, None));
}

/// The lead's answers of sections 7 and 8 as the cabinet stores them: the
/// invoice to another address — an organisation as invoice recipient that
/// does not pay (`lead_invoice_recipients`, the one source of section 7) —,
/// paid by card from a German account through a payment service.
async fn seed_billing_answers(pool: &PgPool, lead_id: Uuid) {
    sqlx::query(
        r#"INSERT INTO lead_invoice_recipients (
               lead_id, recipient, recipient_is_payer, recipient_type, organisation_name,
               street, zip, city, country, email, payment_reason)
           VALUES ($1, 'third_party', false, 'organisation', 'Beispiel GmbH', 'Ringstr. 9',
                   '1010', 'Wien', 'AT', 'rechnung@example.com', 'Arbeitgeber')
           ON CONFLICT (lead_id) DO UPDATE SET
               recipient = EXCLUDED.recipient,
               recipient_is_payer = EXCLUDED.recipient_is_payer,
               recipient_type = EXCLUDED.recipient_type,
               first_name = NULL, last_name = NULL,
               organisation_name = EXCLUDED.organisation_name,
               street = EXCLUDED.street, zip = EXCLUDED.zip, city = EXCLUDED.city,
               country = EXCLUDED.country, email = EXCLUDED.email,
               payment_reason = EXCLUDED.payment_reason"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payment_method = 'card', account_country = 'DE', account_holder = 'Erika Zahler',
               bank_name = 'Musterbank', via_third_party = true,
               via_third_party_details = 'Zahlungsdienst Beispiel'
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
}

/// The 16 keys of sections 7 and 8 of a declaration as the API shows them.
fn billing_keys(declaration: &Value) -> Value {
    let mut keys = serde_json::Map::new();
    for key in [
        "invoice_to",
        "invoice_name",
        "invoice_street",
        "invoice_zip",
        "invoice_city",
        "invoice_country",
        "invoice_email",
        "invoice_vat_id",
        "invoice_tax_number",
        "payment_method",
        "payment_method_details",
        "account_country",
        "account_holder",
        "bank_name",
        "via_third_party",
        "via_third_party_details",
    ] {
        keys.insert(key.to_string(), declaration[key].clone());
    }
    Value::Object(keys)
}

#[tokio::test]
async fn a_staff_save_keeps_the_leads_invoice_recipient_and_payment_route() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let ceo = app.bearer("ceo");
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");

    // Staff declared the third party; the lead answered sections 7 and 8 in
    // the cabinet. The staff GET shows all 16 keys.
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(third_party_payer())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let empty = billing_keys(&body["declaration"]);
    assert!(
        empty.as_object().unwrap().values().all(Value::is_null),
        "{body}"
    );
    seed_billing_answers(pool, lead_id).await;
    let (status, body) = json_request(&app, "GET", &path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let answered = billing_keys(&body["declaration"]);
    assert_eq!(answered["invoice_to"], "other", "{body}");
    assert_eq!(answered["invoice_name"], "Beispiel GmbH", "{body}");
    assert_eq!(answered["payment_method"], "card", "{body}");
    assert_eq!(answered["via_third_party"], true, "{body}");
    assert!(answered["invoice_vat_id"].is_null(), "{body}");

    // The staff form of an older client (none of the keys) wipes nothing;
    // the audit row is written as before.
    let mut corrected = third_party_payer();
    corrected["street"] = json!("Ringstr. 11");
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(corrected)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["declaration"]["street"], "Ringstr. 11", "{body}");
    assert_eq!(billing_keys(&body["declaration"]), answered, "{body}");

    // The lead's keys are not staff's; the two tax fields are: sent they are
    // stored, absent they stay, `null` clears.
    let mut not_theirs = third_party_payer();
    not_theirs["invoice_to"] = json!("self");
    let (status, _) = json_request(&app, "POST", &path, &ceo, Some(not_theirs)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let mut taxed = third_party_payer();
    taxed["invoice_vat_id"] = json!(" ATU12345678 ");
    taxed["invoice_tax_number"] = json!("12/345/67890");
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(taxed)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["declaration"]["invoice_vat_id"], "ATU12345678",
        "{body}"
    );
    assert_eq!(
        body["declaration"]["invoice_tax_number"], "12/345/67890",
        "{body}"
    );
    assert_eq!(body["declaration"]["payment_method"], "card", "{body}");
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(third_party_payer())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["declaration"]["invoice_vat_id"], "ATU12345678",
        "{body}"
    );
    let mut cleared = third_party_payer();
    cleared["invoice_vat_id"] = json!(null);
    cleared["invoice_tax_number"] = json!("");
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(cleared)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["declaration"]["invoice_vat_id"].is_null(), "{body}");
    assert!(
        body["declaration"]["invoice_tax_number"].is_null(),
        "{body}"
    );
    let mut too_long = third_party_payer();
    too_long["invoice_vat_id"] = json!("x".repeat(21));
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(too_long)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "invoice_vat_id_too_long", "{body}");

    sqlx::query("UPDATE lead_payer_declarations SET via_third_party_kind = 'person', contact_consent_at = now(), cost_estimate_consent_at = now() WHERE lead_id = $1")
        .bind(lead_id).execute(pool).await.unwrap();

    // Another payer named by staff: the payment route was the first payer's
    // answer and goes; where the invoice goes stays.
    let mut renamed = third_party_payer();
    renamed["last_name"] = json!("Anders");
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(renamed)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let after = billing_keys(&body["declaration"]);
    assert_eq!(after["invoice_to"], "other", "{body}");
    assert_eq!(after["invoice_name"], "Beispiel GmbH", "{body}");
    assert!(after["payment_method"].is_null(), "{body}");
    assert!(after["account_holder"].is_null(), "{body}");
    assert!(after["via_third_party"].is_null(), "{body}");
    assert!(after["via_third_party_details"].is_null(), "{body}");
    let reset: bool = sqlx::query_scalar("SELECT via_third_party_kind IS NULL AND contact_consent_at IS NULL AND cost_estimate_consent_at IS NULL FROM lead_payer_declarations WHERE lead_id = $1")
        .bind(lead_id).fetch_one(pool).await.unwrap();
    assert!(
        reset,
        "the new payer cannot inherit consents or a route subtype"
    );

    let audit_is_metadata_only: bool = sqlx::query_scalar(
        "SELECT old_value IS NULL AND new_value IS NULL AND context ? 'changed_fields' FROM audit_log WHERE action = 'update_lead_payer_declaration' AND entity_id = $1 ORDER BY id DESC LIMIT 1",
    ).bind(lead_id).fetch_one(pool).await.unwrap();
    assert!(
        audit_is_metadata_only,
        "payer changes must not put identity or bank values in audit snapshots"
    );

    // The patient pays himself: "to the payer" would be no answer; another
    // address still is. The lead named the third party as the recipient who
    // pays: section 7 reads "to the payer" while that third party pays.
    seed_billing_answers(pool, lead_id).await;
    sqlx::query(
        r#"UPDATE lead_invoice_recipients r
           SET recipient_is_payer = true, recipient_type = 'person',
               first_name = d.first_name, last_name = d.last_name,
               organisation_name = NULL, payment_reason = NULL
           FROM lead_payer_declarations d
           WHERE d.lead_id = r.lead_id AND r.lead_id = $1"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (_, body) = json_request(&app, "GET", &path, &ceo, None).await;
    assert_eq!(body["declaration"]["invoice_to"], "payer", "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({
            "payer_kind": "self",
            "acts_on_own_account": true,
            "source_of_funds": "savings"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let own = billing_keys(&body["declaration"]);
    // The recipient who paid follows: the patient receives the invoice (QA 2026-10-31, C4).
    assert_eq!(own["invoice_to"], "self", "{body}");
    assert!(own["payment_method"].is_null(), "{body}");
    // Section 7 is never written onto the declaration (its columns are
    // history since 2026-10-23).
    let stored: (Option<String>, Option<String>, Option<bool>) = sqlx::query_as(
        "SELECT invoice_to, payment_method, via_third_party FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(stored, (None, None, None));
}

#[tokio::test]
async fn the_self_payers_source_of_funds_from_the_cabinet_counts_and_survives_staff_saves() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let ceo = app.bearer("ceo");
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let missing = |body: &Value| -> Vec<String> {
        body["status"]["missing"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    };

    // Staff said the patient pays and left the source of funds open: without
    // a trigger of the enhanced check it is not asked (owner 2026-10-19).
    let own = json!({ "payer_kind": "self", "acts_on_own_account": true });
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(own.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(missing(&body).is_empty(), "{body}");
    assert_eq!(body["status"]["source_of_funds_required"], false, "{body}");
    assert!(body["declaration"]["self_funds_source"].is_null());
    assert!(body["declaration"]["self_funds_description"].is_null());

    // The lead stated it in the cabinet's extra step: one choice and its
    // words. That is the declaration's source of funds; staff need not
    // repeat it.
    sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET self_funds_source = 'other', self_funds_description = 'Stipendium'
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (status, body) = json_request(&app, "GET", &path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["declaration"]["self_funds_source"], "other", "{body}");
    assert_eq!(body["declaration"]["self_funds_description"], "Stipendium");
    assert!(missing(&body).is_empty(), "{body}");
    assert_eq!(body["status"]["complete"], true, "{body}");
    let (_, lead) =
        json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &ceo, None).await;
    assert!(!has_reason(&lead, "Source of funds is missing"), "{lead}");

    assert_eq!(body["funds"]["patient"]["entered_by"], "lead", "{body}");
    assert_eq!(
        body["funds"]["patient"]["text"], "Sonstiges: Stipendium",
        "{body}"
    );

    // One source per person (owner decision 2026-10-23): a staff save
    // without the keys keeps the lead's answer, and staff's own choice of an
    // older client is no second record (not written).
    let (status, body) = json_request(
        &app,
        "POST",
        &path,
        &ceo,
        Some(json!({ "payer_kind": "self", "acts_on_own_account": true, "source_of_funds": "savings" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["declaration"]["source_of_funds"].is_null(), "{body}");
    assert_eq!(body["declaration"]["self_funds_source"], "other", "{body}");
    assert_eq!(body["funds"]["patient"]["entered_by"], "lead", "{body}");
    // Staff correct the lead's record itself in the AML form: marked as
    // entered by staff, audited in the same transaction.
    let mut written = own.clone();
    written["self_funds_source"] = json!("income");
    written["self_funds_description"] = json!("Gehalt als Lehrerin");
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(written)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["declaration"]["self_funds_source"], "income", "{body}");
    assert_eq!(
        body["declaration"]["self_funds_entered_by"], "staff",
        "{body}"
    );
    assert_eq!(body["funds"]["patient"]["entered_by"], "staff", "{body}");
    assert_eq!(
        body["funds"]["patient"]["text"], "Einkommen: Gehalt als Lehrerin",
        "{body}"
    );
    let audited: Value = sqlx::query_scalar(
        r#"SELECT context FROM audit_log
           WHERE action = 'update_lead_payer_declaration' AND entity_id = $1
           ORDER BY id DESC LIMIT 1"#,
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(audited["self_funds_entered_by"], "staff", "{audited}");
    let changed = audited["changed_fields"].to_string();
    assert!(changed.contains("self_funds_source"), "{audited}");
    assert!(
        !audited.to_string().contains("Lehrerin"),
        "no values: {audited}"
    );
    let mut refused = own.clone();
    refused["self_funds_source"] = json!("employment");
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(refused)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "self_funds_source_invalid", "{body}");
    sqlx::query(
        "UPDATE lead_payer_declarations SET self_funds_source = 'other', self_funds_description = 'Stipendium' WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();

    // Without the words for "other" the lead's answer is incomplete.
    sqlx::query(
        "UPDATE lead_payer_declarations SET self_funds_description = NULL, source_of_funds = NULL WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (_, body) = json_request(&app, "GET", &path, &ceo, None).await;
    assert!(
        missing(&body).is_empty(),
        "not asked without a trigger: {body}"
    );

    // A third party pays: the patient's own source goes with the save (the
    // table refuses it for a third party), the payer's source is the payer's
    // own answer.
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(third_party_payer())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["declaration"]["self_funds_source"].is_null(), "{body}");
    let refused = sqlx::query(
        "UPDATE lead_payer_declarations SET self_funds_source = 'savings' WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(pool)
    .await;
    assert!(refused.is_err(), "a third party holds no self-payer source");
    let refused = sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payer_kind = 'self', self_funds_source = 'employment' WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await;
    assert!(refused.is_err(), "only the five choices of the extra step");
}

#[tokio::test]
async fn the_payers_messenger_and_the_patients_word_on_its_funds_follow_the_payer() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let ceo = app.bearer("ceo");
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");

    // Staff name a sister with a WhatsApp number (the two new kinds of
    // relationship are accepted).
    let mut sister = third_party_payer();
    sister["relationship_kind"] = json!("sibling");
    sister["messenger"] = json!(" +43 660 1234 ");
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(sister.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["declaration"]["messenger"], "+43 660 1234", "{body}");
    assert_eq!(
        body["declaration"]["relationship_kind"], "sibling",
        "{body}"
    );
    let mut grandmother = sister.clone();
    grandmother["relationship_kind"] = json!("grandparent");
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(grandmother)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["declaration"]["relationship_kind"], "grandparent");
    let mut too_long = sister.clone();
    too_long["messenger"] = json!("1".repeat(61));
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(too_long)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "payer_messenger_too_long", "{body}");

    // The patient said in the cabinet what he knows of her funds.
    sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payer_funds_source_stated = 'savings',
               payer_funds_description_stated = 'Ersparnisse aus ihrem Gehalt'
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();

    // A staff form of an older client leaves the key out: both stay.
    let mut older = sister.clone();
    older.as_object_mut().unwrap().remove("messenger");
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(older)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["declaration"]["messenger"], "+43 660 1234", "{body}");
    assert_eq!(
        body["declaration"]["payer_funds_source_stated"], "savings",
        "{body}"
    );
    assert_eq!(
        body["declaration"]["payer_funds_description_stated"], "Ersparnisse aus ihrem Gehalt",
        "{body}"
    );
    // The patient's word is no declaration of the payer.
    assert_eq!(body["declaration"]["source_of_funds"], "business_income");

    // Another payer: the number and the patient's word go.
    let mut other = sister.clone();
    other["first_name"] = json!("Mia");
    other.as_object_mut().unwrap().remove("messenger");
    let (status, body) = json_request(&app, "POST", &path, &ceo, Some(other)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["declaration"]["messenger"].is_null(), "{body}");
    assert!(
        body["declaration"]["payer_funds_source_stated"].is_null(),
        "{body}"
    );
    let refused = sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payer_kind = 'self', payer_type = NULL, first_name = NULL, last_name = NULL,
               date_of_birth = NULL, street = NULL, zip = NULL, city = NULL, country = NULL,
               citizenships = '{}', relationship = NULL, relationship_kind = NULL,
               email = NULL, phone = NULL, contact_consent_at = NULL,
               cost_estimate_consent_at = NULL, messenger = '+49 1'
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await;
    assert!(refused.is_err(), "a self-payer has no payer messenger");
}

async fn payer_informed(
    pool: &PgPool,
    lead_id: Uuid,
) -> (Option<chrono::DateTime<chrono::Utc>>, Option<Uuid>) {
    sqlx::query_as(
        "SELECT payer_informed_at, payer_informed_by FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Phase 3a, risk 5: the invitation of the payer's own link records that the
/// payer was informed; a staff save without the checkbox (an older client
/// above all) keeps that record for the same payer, and only for it.
#[tokio::test]
async fn a_staff_save_keeps_the_payer_informed_by_the_payers_link() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let manager = app.bearer("patient_manager");
    let (_, manager_id) = *app
        .users
        .iter()
        .find(|(role, _)| *role == "patient_manager")
        .unwrap();
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let mut unticked = third_party_payer();
    unticked.as_object_mut().unwrap().remove("payer_informed");
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(unticked.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["declaration"]["payer_informed_at"].is_null(), "{body}");

    // The link was mailed to this payer, and its invitation recorded that
    // the payer was informed (as `POST /leads/{id}/payer-link` does).
    let link_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO lead_payer_links (lead_id, token_hash, email, language, payer_key, sent_by,
                                         expires_at)
           SELECT lead_id, $2, email, 'de',
                  jsonb_build_array(payer_type, organisation_name, first_name, last_name,
                                    date_of_birth),
                  $3, now() + interval '30 days'
           FROM lead_payer_declarations WHERE lead_id = $1
           RETURNING id"#,
    )
    .bind(lead_id)
    .bind("c3".repeat(32))
    .bind(manager_id)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO lead_payer_link_emails
               (lead_id, link_id, kind, recipient, language, status, provider_message_id, sent_by)
           VALUES ($1, $2, 'invitation', 'erika.zahler@example.org', 'de', 'sent', 'email_1', $3)"#,
    )
    .bind(lead_id)
    .bind(link_id)
    .bind(manager_id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payer_informed_at = now() - interval '1 day', payer_informed_by = $2
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(manager_id)
    .execute(pool)
    .await
    .unwrap();
    let informed = payer_informed(pool, lead_id).await;
    assert_eq!(informed.1, Some(manager_id));

    // A correction without the checkbox keeps it.
    let mut corrected = unticked.clone();
    corrected["street"] = json!("Ringstr. 11");
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(corrected.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["declaration"]["street"], "Ringstr. 11", "{body}");
    assert_eq!(payer_informed(pool, lead_id).await, informed);
    let revoked: Option<String> =
        sqlx::query_scalar("SELECT revoked_reason FROM lead_payer_links WHERE id = $1")
            .bind(link_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(revoked.is_none(), "the same payer keeps the link");

    // A cosmetic correction of the name (case, a trailing space) is the same
    // payer too (QA 2026-10-24, C-5): the record stays, the identity is not
    // dated anew, the readiness does not ask to inform the payer again.
    let identity_changed_at = async |pool: &PgPool| -> Option<chrono::DateTime<chrono::Utc>> {
        sqlx::query_scalar(
            "SELECT identity_changed_at FROM lead_payer_declarations WHERE lead_id = $1",
        )
        .bind(lead_id)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let dated = identity_changed_at(pool).await;
    // Built on the corrected form: the street stays "Ringstr. 11", so only
    // the spelling of the name differs from what is stored.
    let mut cosmetic = corrected.clone();
    cosmetic["first_name"] = json!("ERIKA ");
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(cosmetic)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["declaration"]["first_name"], "ERIKA", "{body}");
    assert_eq!(payer_informed(pool, lead_id).await, informed, "{body}");
    assert!(
        body["declaration"]["payer_informed_at"].is_string(),
        "{body}"
    );
    assert!(
        !body["status"]["missing"]
            .as_array()
            .is_some_and(|missing| missing.contains(&json!("payer_not_informed"))),
        "{body}"
    );
    assert_eq!(identity_changed_at(pool).await, dated, "{body}");
    let context: Value = sqlx::query_scalar(
        r#"SELECT context FROM audit_log
           WHERE action = 'update_lead_payer_declaration' AND entity_id = $1
           ORDER BY id DESC LIMIT 1"#,
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(context["identity_changed"], false, "{context}");
    assert_eq!(
        context["changed_fields"],
        json!(["first_name"]),
        "{context}"
    );

    // Staff reviewed this payer's PEP status.
    sqlx::query(
        r#"UPDATE leads
           SET wizard_state = jsonb_build_object('aml_enhanced_due_diligence',
               jsonb_build_object('pepReviews', jsonb_build_object('payer',
                   jsonb_build_object('checked', true, 'isPep', false,
                                      'checkedOn', '2026-10-20', 'checkedBy', 'Erste Prüferin'))))
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();

    // Another payer was not informed by that link, and the link ends.
    let mut other = unticked;
    other["first_name"] = json!("Anna");
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(other)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(payer_informed(pool, lead_id).await, (None, None));
    // The review was of the previous payer: it does not stand for Anna.
    let review: Option<Value> = sqlx::query_scalar(
        "SELECT wizard_state #> '{aml_enhanced_due_diligence,pepReviews,payer}' FROM leads WHERE id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(review.is_none(), "{review:?}");
    let revoked: Option<String> =
        sqlx::query_scalar("SELECT revoked_reason FROM lead_payer_links WHERE id = $1")
            .bind(link_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(revoked.as_deref(), Some("payer_changed"));
}

/// A converted patient (adult, full address) whose lead declared `payer`,
/// as the conversion leaves them: the lead converted, the declaration
/// linked to the patient.
async fn seed_converted_patient(app: &TestApp, payer_kind: &str, third_party: bool) -> Uuid {
    let pool = app.pool();
    let tag = Uuid::new_v4().simple().to_string();
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by,
                                 email, phone_primary, languages, residence_country,
                                 address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Ben', 'Muster', DATE '1980-05-05', 'male', $2, $3, '+49 30 1', '{de}',
                   'DE', 'Patientenweg 3', '10117', 'Berlin', 'DE')
           RETURNING id"#,
    )
    .bind(format!("P-CONV-{tag}"))
    .bind(app.suite.admin_id)
    .bind(format!("ben-{tag}@example.com"))
    .fetch_one(pool)
    .await
    .unwrap();
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, date_of_birth, legal_sex,
                              qualification_status, compliance_status, intake_source,
                              converted_patient_id, status_changed_at)
           VALUES ('Ben', 'Muster', $1, DATE '1980-05-05', 'male', 'converted', 'signed',
                   'staff_wizard', $2, now() - interval '1 hour')
           RETURNING id"#,
    )
    .bind(format!("ben-lead-{tag}@example.com"))
    .bind(patient_id)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO lead_payer_declarations (
               lead_id, patient_id, payer_kind, payer_type, first_name, last_name, date_of_birth,
               street, zip, city, country, citizenships, relationship_kind, email, phone,
               source_of_funds, payer_informed_at)
           VALUES ($1, $2, $3,
                   CASE WHEN $4 THEN 'person' END, CASE WHEN $4 THEN 'Viktor' END,
                   CASE WHEN $4 THEN 'Zahler' END, CASE WHEN $4 THEN DATE '1970-05-01' END,
                   CASE WHEN $4 THEN 'Ringstr. 9' END, CASE WHEN $4 THEN '1010' END,
                   CASE WHEN $4 THEN 'Wien' END, CASE WHEN $4 THEN 'AT' END,
                   CASE WHEN $4 THEN '{AT}'::text[] ELSE '{}'::text[] END,
                   CASE WHEN $4 THEN 'relative' END,
                   CASE WHEN $4 THEN 'viktor.zahler@example.com' END,
                   CASE WHEN $4 THEN '+43 1 0000000' END,
                   'employment', CASE WHEN $4 THEN now() END)"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .bind(payer_kind)
    .bind(third_party)
    .execute(pool)
    .await
    .unwrap();
    patient_id
}

/// Name, role, e-mail, relationship, city, country and relation of an
/// order's payer.
type OrderPayerRow = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<Uuid>,
);

/// The payer of an order as the card and the dialog read it.
async fn full_order_payer(pool: &PgPool, order_id: Uuid) -> Value {
    let row: OrderPayerRow = sqlx::query_as(
        r#"SELECT payer_contact_name, payer_role, payer_contact_email, payer_contact_relationship,
                  payer_address_city, payer_address_country, payer_patient_relation_id
           FROM orders WHERE id = $1"#,
    )
    .bind(order_id)
    .fetch_one(pool)
    .await
    .unwrap();
    json!({
        "name": row.0,
        "role": row.1,
        "email": row.2,
        "relationship": row.3,
        "city": row.4,
        "country": row.5,
        "relation_id": row.6,
    })
}

async fn order_payer_audit(pool: &PgPool, order_id: Uuid) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT context FROM audit_log WHERE action = 'set_order_payer' AND entity_id = $1
         ORDER BY id",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_new_order_of_a_converted_patient_starts_with_the_declared_third_party() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let ceo = app.bearer("ceo");
    let declared = seed_converted_patient(&app, "third_party", true).await;
    let viktor = json!({
        "name": "Viktor Zahler",
        "role": "cost_bearer",
        "email": "viktor.zahler@example.com",
        "relationship": "Verwandte/r",
        "city": "Wien",
        "country": "AT",
        "relation_id": null,
    });

    // POST /orders for the patient: the declared payer, audited with its
    // source.
    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &ceo,
        Some(json!({ "patient_id": declared, "needs_description": "Nachsorge" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let order_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    assert_eq!(full_order_payer(pool, order_id).await, viktor);
    let audits = order_payer_audit(pool, order_id).await;
    assert_eq!(audits.len(), 1, "{audits:?}");
    assert_eq!(audits[0]["source"], "patient_payer_declaration");
    assert_eq!(audits[0]["patient_id"], declared.to_string());
    assert!(audits[0]["lead_id"].is_string(), "{audits:?}");

    // The patient order wizard pre-sets the same payer in its transaction.
    let request_id = Uuid::new_v4();
    let (status, intake) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{declared}/order-intakes"),
        &ceo,
        Some(json!({ "request_id": request_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{intake}");
    assert_eq!(full_order_payer(pool, request_id).await, viktor);
    assert_eq!(order_payer_audit(pool, request_id).await.len(), 1);

    // A self-payer sets nothing.
    let own = seed_converted_patient(&app, "self", false).await;
    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &ceo,
        Some(json!({ "patient_id": own, "needs_description": "Nachsorge" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let order_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    assert!(full_order_payer(pool, order_id).await["name"].is_null());
    assert!(order_payer_audit(pool, order_id).await.is_empty());

    // A default payer relation set by staff wins over the declaration: the
    // order starts without a payer and the invoice takes the relation.
    let with_default = seed_converted_patient(&app, "third_party", true).await;
    sqlx::query(
        r#"INSERT INTO patient_relations (patient_id, related_name, relation_type, is_default_payer,
                                          address_street, address_zip, address_city, address_country)
           VALUES ($1, 'Olga Zahler', 'sibling', true, 'Nebenweg 2', '10115', 'Berlin', 'DE')"#,
    )
    .bind(with_default)
    .execute(pool)
    .await
    .unwrap();
    let (status, created) = json_request(
        &app,
        "POST",
        "/api/v1/orders",
        &ceo,
        Some(json!({ "patient_id": with_default, "needs_description": "Nachsorge" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let order_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    assert!(full_order_payer(pool, order_id).await["name"].is_null());
    assert!(order_payer_audit(pool, order_id).await.is_empty());
}

/// Owner decisions 2026-10-22: staff enter an organisation payer's legal
/// form and register number (locked once the payer answered through its own
/// link), and a new payer phone that is no phone number is refused at its
/// field; a stored legacy number still lets the other fields save.
#[tokio::test]
async fn staff_enter_an_organisations_register_data_and_a_wrong_payer_phone_is_refused() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let pm = app.bearer("patient_manager");
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");

    let mut body = organisation_payer();
    body["phone"] = json!("12");
    let (status, error) = json_request(&app, "POST", &path, &pm, Some(body)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["error"], "payer_phone_invalid");
    assert_eq!(error["field"], "phone");

    let mut body = organisation_payer();
    body["phone"] = json!("+43 1 5550100");
    body["organisation_legal_form"] = json!(" GmbH ");
    body["organisation_register_number"] = json!("FN 12345a");
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(body.clone())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let declaration = &saved["declaration"];
    assert_eq!(declaration["organisation_legal_form"], "GmbH", "{saved}");
    assert_eq!(declaration["organisation_register_number"], "FN 12345a");
    assert_eq!(declaration["organisation_details_locked"], false);

    // Only the register number changes: the declaration itself stays.
    body["organisation_register_number"] = json!("FN 99999b");
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(body.clone())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["declaration"]["organisation_register_number"],
        "FN 99999b"
    );
    let mut too_long = body.clone();
    too_long["organisation_legal_form"] = json!("x".repeat(101));
    let (status, error) = json_request(&app, "POST", &path, &pm, Some(too_long)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["field"], "organisation_legal_form");

    // A legacy number stored before the rule: the other fields still save.
    sqlx::query("UPDATE lead_payer_declarations SET phone = '12' WHERE lead_id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    let mut legacy = body.clone();
    legacy["phone"] = json!("12");
    legacy["city"] = json!("Graz");
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(legacy)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["declaration"]["city"], "Graz");

    // The payer answered through its own link: staff no longer write them.
    sqlx::query(
        "INSERT INTO lead_payer_statements (lead_id, source, submitted_at)
         VALUES ($1, 'link', now())
         ON CONFLICT (lead_id) DO UPDATE SET submitted_at = now()",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let mut locked = body;
    locked["phone"] = json!("12");
    locked["city"] = json!("Graz");
    locked["organisation_legal_form"] = json!("AG");
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(locked)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["declaration"]["organisation_legal_form"], "GmbH");
    assert_eq!(saved["declaration"]["organisation_details_locked"], true);
}

/// QA 2026-10-25, F-G2 (S1): a value added where the payer had none — an
/// e-mail address, the date of birth the cabinet does not ask for — completes
/// the same payer: the patient's two consents, the payer's link and the
/// record that the payer was informed stay, and the identity is not dated
/// anew.
#[tokio::test]
async fn completing_the_payer_keeps_consents_link_and_informed_record() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let manager = app.bearer("patient_manager");
    let (_, manager_id) = *app
        .users
        .iter()
        .find(|(role, _)| *role == "patient_manager")
        .unwrap();
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let mut sparse = third_party_payer();
    for key in ["date_of_birth", "email", "payer_informed"] {
        sparse.as_object_mut().unwrap().remove(key);
    }
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(sparse.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET contact_consent_at = now() - interval '2 days',
               cost_estimate_consent_at = now() - interval '2 days'
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    type Kept = (
        Option<chrono::DateTime<chrono::Utc>>,
        Option<chrono::DateTime<chrono::Utc>>,
        Option<chrono::DateTime<chrono::Utc>>,
        Option<chrono::DateTime<chrono::Utc>>,
    );
    let kept = async |pool: &PgPool| -> Kept {
        sqlx::query_as(
            r#"SELECT contact_consent_at, cost_estimate_consent_at, payer_informed_at,
                      identity_changed_at
               FROM lead_payer_declarations WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let before = kept(pool).await;
    assert!(before.0.is_some() && before.1.is_some(), "{before:?}");

    // (c) An e-mail address added to a payer without one.
    let mut with_email = sparse.clone();
    with_email["email"] = json!("erika.zahler@example.org");
    let (status, body) =
        json_request(&app, "POST", &path, &manager, Some(with_email.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(kept(pool).await, before, "{body}");

    // The link goes to that address; its invitation informed the payer.
    let link_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO lead_payer_links (lead_id, token_hash, email, language, payer_key, sent_by,
                                         expires_at)
           SELECT lead_id, $2, email, 'de',
                  jsonb_build_array(payer_type, organisation_name, first_name, last_name,
                                    date_of_birth),
                  $3, now() + interval '30 days'
           FROM lead_payer_declarations WHERE lead_id = $1
           RETURNING id"#,
    )
    .bind(lead_id)
    .bind("c4".repeat(32))
    .bind(manager_id)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO lead_payer_link_emails
               (lead_id, link_id, kind, recipient, language, status, provider_message_id, sent_by)
           VALUES ($1, $2, 'invitation', 'erika.zahler@example.org', 'de', 'sent', 'email_2', $3)"#,
    )
    .bind(lead_id)
    .bind(link_id)
    .bind(manager_id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payer_informed_at = now() - interval '1 day', payer_informed_by = $2
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(manager_id)
    .execute(pool)
    .await
    .unwrap();
    let before = kept(pool).await;
    assert!(before.2.is_some(), "{before:?}");

    // (a) Staff add the date of birth without ticking "informed": the link
    // of the payer without one still names this payer.
    let mut born = with_email.clone();
    born["date_of_birth"] = json!("1958-03-14");
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(born.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["declaration"]["date_of_birth"], "1958-03-14", "{body}");
    assert_eq!(kept(pool).await, before, "{body}");
    let revoked: Option<String> =
        sqlx::query_scalar("SELECT revoked_reason FROM lead_payer_links WHERE id = $1")
            .bind(link_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(revoked.is_none(), "the completed payer keeps the link");

    // (b) Another date of birth than the one set: another payer.
    let mut other = born.clone();
    other["date_of_birth"] = json!("1959-03-14");
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(other)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let after = kept(pool).await;
    assert_eq!((after.0, after.1, after.2), (None, None, None), "{body}");
    assert_ne!(after.3, before.3, "the identity is dated anew");
    let revoked: Option<String> =
        sqlx::query_scalar("SELECT revoked_reason FROM lead_payer_links WHERE id = $1")
            .bind(link_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(revoked.as_deref(), Some("payer_changed"));
}

/// A generated document of the lead's order.
async fn seed_generated_document(
    app: &TestApp,
    lead_id: Uuid,
    order_id: Uuid,
    template: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
               id, lead_id, order_id, auto_name, original_filename, art, category, status,
               visibility, is_medical, mime_type, file_size, version_root_document_id,
               version_number, uploaded_by, generated_template_id
           ) VALUES ($1, $2, $3, $4, $4, $4, 'administrative', 'active', 'internal', false,
                     'application/pdf', 1234, $1, 1, $5, $4)"#,
    )
    .bind(id)
    .bind(lead_id)
    .bind(order_id)
    .bind(template)
    .bind(app.suite.admin_id)
    .execute(app.pool())
    .await
    .unwrap();
    id
}

/// QA 2026-11-01, Z2 BUG-1: moved to self-pay, the Einzelauftrag still named the
/// third party, could be signed and the lead converted; the old payer papers
/// stayed active.
#[tokio::test]
async fn a_payer_change_outdates_the_order_document_and_the_payers_papers() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let (_, order_id) = seed_lead_order(&app, lead_id).await;
    let pm = app.bearer("patient_manager");
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");

    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(third_party_payer())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let order_document = seed_generated_document(&app, lead_id, order_id, "single_order").await;
    let estimate = seed_generated_document(&app, lead_id, order_id, "order_cost_estimate").await;
    let unsigned_paper =
        seed_generated_document(&app, lead_id, order_id, "cost_coverage_declaration").await;
    let signed_paper =
        seed_generated_document(&app, lead_id, order_id, "patient_payer_statement").await;
    sqlx::query("UPDATE documents SET signed_at = now() WHERE id = $1")
        .bind(signed_paper)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE orders SET signed_patient = true, signed_patient_at = now() WHERE id = $1")
        .bind(order_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE lead_payer_declarations
         SET contact_consent_at = now(), contact_consent_recorded_how = 'phone'
         WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let current = |document: Uuid| async move {
        sqlx::query_scalar::<_, Option<bool>>("SELECT document_terms_current($1)")
            .bind(document)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    assert_eq!(current(order_document).await, Some(true));

    // Saving the same payer again changes nothing.
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(third_party_payer())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(current(order_document).await, Some(true));

    let (status, saved) = json_request(
        &app,
        "POST",
        &path,
        &pm,
        Some(json!({"payer_kind": "self", "acts_on_own_account": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    assert_eq!(current(order_document).await, Some(false));
    // The client's estimate prints the Auftraggeber, no third-party payer.
    assert_eq!(current(estimate).await, Some(true));
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert_eq!(
        readiness_check(&lead, "order_document_generated")["passed"],
        false,
        "{lead}"
    );
    let signed_patient: bool =
        sqlx::query_scalar("SELECT signed_patient FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(
        !signed_patient,
        "the signed version names the previous payer"
    );
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log
         WHERE action = 'reset_order_client_signature' AND entity_id = $1
           AND context ->> 'reason' = 'payer_changed'",
    )
    .bind(order_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    let status_of = |document: Uuid| async move {
        sqlx::query_scalar::<_, String>("SELECT status FROM documents WHERE id = $1")
            .bind(document)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    assert_eq!(status_of(unsigned_paper).await, "archived");
    // How a consent was given goes with the consent (Z2).
    let recorded_how: Option<String> = sqlx::query_scalar(
        "SELECT contact_consent_recorded_how FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(recorded_how, None);

    // Z2 BUG-2: a sent form takes no answer in the cabinet, so staff enter
    // the route of a self-payer.
    let route = format!("{path}/payment-route");
    let cash = json!({ "payment_method": "cash" });
    let (status, body) = json_request(&app, "POST", &route, &pm, Some(cash.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    sqlx::query("UPDATE leads SET portal_submitted_at = now() WHERE id = $1")
        .bind(lead_id)
        .execute(pool)
        .await
        .unwrap();
    let (status, body) = json_request(&app, "POST", &route, &pm, Some(cash)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["declaration"]["payment_method"], "cash", "{body}");
    assert_eq!(
        status_of(signed_paper).await,
        "active",
        "a signed paper is the record"
    );

    // A document made after the change counts again.
    let new_version = seed_generated_document(&app, lead_id, order_id, "single_order").await;
    sqlx::query(
        "UPDATE documents SET created_at = (SELECT payer_terms_changed_at FROM orders WHERE id = $2)
         WHERE id = $1",
    )
    .bind(new_version)
    .bind(order_id)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(current(new_version).await, Some(true));
}

/// Owner decision 2026-11-01: a counted paper from before the person named now
/// stays counted and raises a hint; the same person at a new address does not.
#[tokio::test]
async fn papers_from_before_another_payer_raise_a_hint_not_a_block() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let (_, order_id) = seed_lead_order(&app, lead_id).await;
    let pm = app.bearer("patient_manager");
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(third_party_payer())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let disclosure =
        seed_generated_document(&app, lead_id, order_id, "payer_self_disclosure").await;
    sqlx::query("UPDATE documents SET signed_at = now() WHERE id = $1")
        .bind(disclosure)
        .execute(pool)
        .await
        .unwrap();
    let (_, before) = json_request(&app, "GET", &path, &pm, None).await;
    assert_eq!(
        before["status"]["identification"]["papers_predate_payer"], false,
        "{before}"
    );
    let payer_since = before["status"]["identification"]["payer_since"].clone();
    assert!(payer_since.is_string(), "{before}");

    let mut moved = third_party_payer();
    moved["street"] = json!("Neue Gasse 1");
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(moved)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let identification = &saved["status"]["identification"];
    assert_eq!(identification["papers_predate_payer"], false, "{saved}");
    assert_eq!(identification["payer_since"], payer_since, "{saved}");

    let mut other = third_party_payer();
    other["first_name"] = json!("Olga");
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(other)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let identification = &saved["status"]["identification"];
    assert_eq!(identification["papers_predate_payer"], true, "{saved}");
    // The gate counts it as before.
    assert_eq!(identification["self_disclosure_signed"], true, "{saved}");
    assert_ne!(identification["payer_since"], payer_since, "{saved}");

    // A paper of the new payer ends the hint.
    let own = seed_generated_document(&app, lead_id, order_id, "payer_self_disclosure").await;
    sqlx::query("UPDATE documents SET signed_at = clock_timestamp() WHERE id = $1")
        .bind(own)
        .execute(pool)
        .await
        .unwrap();
    let (_, after) = json_request(&app, "GET", &path, &pm, None).await;
    assert_eq!(
        after["status"]["identification"]["papers_predate_payer"], false,
        "{after}"
    );
}

fn readiness_check<'a>(lead: &'a Value, key: &str) -> &'a Value {
    lead["readiness"]["checks"]
        .as_array()
        .and_then(|checks| checks.iter().find(|check| check["key"] == key))
        .unwrap_or_else(|| panic!("readiness check {key} missing: {lead}"))
}

async fn insert_payer_identity_scan(app: &TestApp, lead_id: Uuid) {
    let document_id = Uuid::new_v4();
    let (_, uploader) = app.users[1];
    sqlx::query(
        r#"INSERT INTO documents (
               id, lead_id, auto_name, original_filename, art, category,
               status, visibility, is_medical, mime_type,
               version_root_document_id, version_number, uploaded_by
           ) VALUES (
               $1, $2, 'Ausweis (Zahler/in)', 'payer-pass.pdf', 'payer_identity', 'identity',
               'active', 'internal', false, 'application/pdf', $1, 1, $3
           )"#,
    )
    .bind(document_id)
    .bind(lead_id)
    .bind(uploader)
    .execute(app.pool())
    .await
    .unwrap();
}

/// QA 2026-10-25, R-8 (owner decision «Блокувати при рівні 2»): a
/// third-party payer at level 2 must have identified himself — the sent
/// questionnaire with an identity document — before the conversion; the
/// conversion refuses with `payer_not_identified`. A level-1 payer without a
/// trigger of his own person converts as before.
#[tokio::test]
async fn a_level_two_third_party_payer_must_be_identified_before_the_conversion() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let pm = app.bearer("patient_manager");
    let ceo = app.bearer("ceo");

    // Level 2: the payer is an Iranian citizen (black list, T6 4 + T4 1).
    let lead_id = seed_lead(pool).await;
    let mut payer = third_party_payer();
    payer["citizenships"] = json!(["IR"]);
    payer["country"] = json!("IR");
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(payer)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, lead) =
        json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert_eq!(status, StatusCode::OK, "{lead}");
    let check = readiness_check(&lead, "payer_identified");
    assert_eq!(check["passed"], false, "{check}");
    assert_eq!(check["blocking_for"], "conversion");
    assert_eq!(check["stage"], "compliance");
    assert!(has_reason(&lead, "Third-party payer is not identified"));
    // The risk gate holds level 2 first; the CEO's release does not lift
    // the payer's identification.
    let convert = format!("/api/v1/leads/{lead_id}/convert");
    let (status, held) = json_request(&app, "POST", &convert, &ceo, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{held}");
    assert_eq!(held["error"], "risk_review_required", "{held}");
    let (status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/risk-assessment/decisions"),
        &ceo,
        Some(json!({ "decision": "release", "reason": "Payer and residence checked in the video call" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{released}");
    let (status, refused) = json_request(&app, "POST", &convert, &ceo, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["code"], "payer_not_identified", "{refused}");
    // The identity document alone is not enough, nor the questionnaire alone.
    insert_payer_identity_scan(&app, lead_id).await;
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert_eq!(readiness_check(&lead, "payer_identified")["passed"], false);

    // The payer sent the questionnaire: identified, no longer this blocker.
    sqlx::query(
        "INSERT INTO lead_payer_statements (lead_id, source, submitted_at, adopted_at)
         VALUES ($1, 'link', now(), now())",
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert_eq!(
        readiness_check(&lead, "payer_identified")["passed"],
        true,
        "{lead}"
    );
    assert!(!has_reason(&lead, "Third-party payer is not identified"));
    let (status, refused) = json_request(&app, "POST", &convert, &ceo, None).await;
    assert_ne!(
        refused["code"], "payer_not_identified",
        "{status} {refused}"
    );

    // Level 1: a Ukrainian aunt (T4 only) needs no questionnaire, as before.
    let lead_id = seed_lead(pool).await;
    let mut payer = third_party_payer();
    payer["citizenships"] = json!(["UA"]);
    payer["country"] = json!("UA");
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(payer)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert_eq!(
        readiness_check(&lead, "payer_identified")["passed"],
        true,
        "{lead}"
    );
    assert!(!has_reason(&lead, "Third-party payer is not identified"));
    let (_, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/convert"),
        &ceo,
        None,
    )
    .await;
    assert_ne!(refused["code"], "payer_not_identified", "{refused}");
}

/// `POST /documents/upload` as the wizard's payer section sends the payer's
/// identity document on the paper path: type "Ausweis (Zahler/in)" on the
/// lead, the optional ID data in the notes.
async fn upload_payer_identity(app: &TestApp, bearer: &str, lead_id: Uuid) -> (StatusCode, Value) {
    let boundary = format!("----gmed-payer-id-{}", Uuid::new_v4().simple());
    let mut body = Vec::new();
    for (name, value) in [
        ("lead_id", lead_id.to_string()),
        ("art", "payer_identity".to_string()),
        ("category", "identity".to_string()),
        (
            "auto_name",
            "Ausweisdokument – Zahler/in Erika Zahler".to_string(),
        ),
        ("document_direction", "incoming".to_string()),
        ("access_category", "internal".to_string()),
        ("is_medical", "false".to_string()),
        ("source_person", "payer".to_string()),
        ("ursprung", "staff_paper_path".to_string()),
        (
            "notes",
            "Reisepass Nr. P7654321, gültig bis 31.12.2031".to_string(),
        ),
    ] {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"payer-pass.pdf\"\r\nContent-Type: application/pdf\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(b"%PDF-1.4 synthetic payer passport scan");
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/documents/upload")
        .header("Authorization", bearer)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = app.suite.app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

/// The text of a generated document's PDF, whitespace collapsed.
async fn document_pdf_text(app: &TestApp, bearer: &str, document_id: &str) -> String {
    let request = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/documents/{document_id}/download"))
        .header("Authorization", bearer)
        .body(Body::empty())
        .unwrap();
    let response = app.suite.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    pdf_extract::extract_text_from_mem(&bytes)
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// DEV re-check V-A7: a level-2 third-party payer without e-mail (or who
/// prefers paper) is identified without any payer link — staff upload the
/// payer's identity document and file the Selbstauskunft generated as a
/// paper form and signed by hand. The conversion then no longer refuses
/// with `payer_not_identified`.
#[tokio::test]
async fn a_level_two_payer_is_identified_on_paper_without_a_payer_link() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let pm = app.bearer("patient_manager");
    let ceo = app.bearer("ceo");

    let lead_id = seed_lead(pool).await;
    let mut payer = third_party_payer();
    payer["citizenships"] = json!(["IR"]);
    payer["country"] = json!("IR");
    payer["email"] = Value::Null;
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let (status, saved) = json_request(&app, "POST", &path, &pm, Some(payer)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    // The risk gate holds level 2 first (the attempt starts the
    // assessment); the CEO releases it.
    let convert = format!("/api/v1/leads/{lead_id}/convert");
    let (status, held) = json_request(&app, "POST", &convert, &ceo, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{held}");
    assert_eq!(held["error"], "risk_review_required", "{held}");
    let (status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/risk-assessment/decisions"),
        &ceo,
        Some(json!({ "decision": "release", "reason": "Payer checked in person" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{released}");
    let (_, declaration) = json_request(&app, "GET", &path, &pm, None).await;
    let identification = &declaration["status"]["identification"];
    assert_eq!(identification["required"], true, "{declaration}");
    assert_eq!(identification["identified"], false, "{declaration}");

    // Without the paper form the Selbstauskunft still waits for the payer.
    let generate = |paper: bool| {
        json!({
            "template_id": "payer_self_disclosure", "lead_id": lead_id,
            "language": "de", "document_language": "de",
            "document_direction": "outgoing", "document_variant": "original",
            "status": "active", "paper_form": paper,
        })
    };
    let (status, refused) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &pm,
        Some(generate(false)),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "payer_not_submitted", "{refused}");

    // (a) The payer's identity document, uploaded by staff.
    let (status, uploaded) = upload_payer_identity(&app, &pm, lead_id).await;
    assert!(status.is_success(), "{status} {uploaded}");
    let (art, category, notes): (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT art, category, notes FROM documents WHERE lead_id = $1 AND art = 'payer_identity'",
    )
    .bind(lead_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(art, "payer_identity");
    assert_eq!(category.as_deref(), Some("identity"));
    assert!(notes.unwrap_or_default().contains("P7654321"));
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert_eq!(readiness_check(&lead, "payer_identified")["passed"], false);

    // (b) The paper Selbstauskunft, generated and signed on paper.
    let (status, generated) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &pm,
        Some(generate(true)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let document_id = generated["id"].as_str().unwrap().to_string();
    let (status, signed) = support::paper_signature(&app.suite.app, &pm, &document_id).await;
    assert_eq!(status, StatusCode::OK, "{signed}");

    let (_, declaration) = json_request(&app, "GET", &path, &pm, None).await;
    let identification = &declaration["status"]["identification"];
    assert_eq!(identification["identified"], true, "{declaration}");
    assert_eq!(identification["self_disclosure_signed"], true);
    assert_eq!(identification["identity_document"], true);
    assert_eq!(identification["statement_sent"], false);
    // The wizard tells a replaced payer's papers by this date.
    assert!(identification["payer_since"].is_string(), "{declaration}");
    let (_, lead) = json_request(&app, "GET", &format!("/api/v1/leads/{lead_id}"), &pm, None).await;
    assert_eq!(
        readiness_check(&lead, "payer_identified")["passed"],
        true,
        "{lead}"
    );
    assert!(!has_reason(&lead, "Third-party payer is not identified"));

    // DEV QA 2026-10-30: the payer's GwG sheet reads the paper ID from the
    // copy's notes, ticks the valid copy and names the paper Selbstauskunft
    // as the measure of section 3.
    let (status, sheet) = json_request(
        &app,
        "POST",
        "/api/v1/documents/generate",
        &ceo,
        Some(json!({
            "template_id": "gwg_identification", "lead_id": lead_id,
            "language": "de", "status": "active",
            "bindings": { "gwg_identification": { "subject": "payer" } },
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sheet}");
    let text = document_pdf_text(&app, &ceo, sheet["id"].as_str().unwrap()).await;
    for expected in [
        "Reisepass, Nr. P7654321, gültig bis 31.12.2031",
        "[X] Die erforderliche Kopie/Fotografie",
        "Selbstauskunft auf Papier, unterschrieben am",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    let links: i64 = sqlx::query_scalar("SELECT count(*) FROM lead_payer_links WHERE lead_id = $1")
        .bind(lead_id)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(links, 0, "no payer link was needed");
    let (status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/convert"),
        &ceo,
        None,
    )
    .await;
    assert_ne!(
        refused["code"], "payer_not_identified",
        "{status} {refused}"
    );
}

/// The payer's stored triggers of `keys`: key and whether it is active.
async fn stored_payer_triggers(pool: &PgPool, lead_id: Uuid, keys: &[&str]) -> Vec<(String, bool)> {
    let triggers: Option<Value> =
        sqlx::query_scalar("SELECT triggers FROM lead_risk_assessments WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_optional(pool)
            .await
            .unwrap();
    triggers
        .and_then(|triggers| triggers.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter(|trigger| {
            trigger["subject"] == "payer"
                && keys.contains(&trigger["key"].as_str().unwrap_or_default())
        })
        .map(|trigger| {
            (
                trigger["key"].as_str().unwrap().to_string(),
                trigger["active"].as_bool().unwrap_or(false),
            )
        })
        .collect()
}

/// Staff enter and correct a third-party payer's payment route in the wizard
/// (owner 2026-10-26): leads.edit only, the payer link's keys and validation
/// with the field named, no route of a self-payer, the source shown, audited
/// with the field names only, and counted for the risk at once.
#[tokio::test]
async fn staff_enter_and_correct_a_third_party_payers_payment_route() {
    let Some(app) = test_app().await else { return };
    let pool = app.pool();
    let lead_id = seed_lead(pool).await;
    let declaration_path = format!("/api/v1/leads/{lead_id}/payer-declaration");
    let path = format!("/api/v1/leads/{lead_id}/payer-declaration/payment-route");
    let manager = app.bearer("patient_manager");

    // Not before a third party is declared.
    let cash = json!({ "payment_method": "cash" });
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(cash.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "payer_not_third_party");
    let (status, body) = json_request(
        &app,
        "POST",
        &declaration_path,
        &manager,
        Some(json!({ "payer_kind": "self", "acts_on_own_account": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(&app, "POST", &path, &manager, Some(cash.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "payer_not_third_party");

    let (status, body) = json_request(
        &app,
        "POST",
        &declaration_path,
        &manager,
        Some(third_party_payer()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["declaration"]["payment_route_source"].is_null(),
        "{body}"
    );
    let (status, started) = json_request(
        &app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/risk-assessment/restart"),
        &app.bearer("ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");

    // Only leads.edit writes it.
    for role in ["billing", "concierge"] {
        let (status, _) =
            json_request(&app, "POST", &path, &app.bearer(role), Some(cash.clone())).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}");
    }
    // The link's validation, field by field; nothing is stored.
    for (body, field) in [
        (json!({ "payment_method": "bitcoin" }), "payment_method"),
        (
            json!({ "payment_method": "bank_transfer", "account_country": "Germany" }),
            "account_country",
        ),
        (
            json!({ "payment_method": "card", "account_holder": "x".repeat(201) }),
            "account_holder",
        ),
        (json!({ "via_third_party": "yes" }), "via_third_party"),
        (json!({ "invoice_vat_id": "ATU12345678" }), "invoice_vat_id"),
        (json!(["cash"]), "body"),
    ] {
        let (status, error) = json_request(&app, "POST", &path, &manager, Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
        assert_eq!(error["error"], "invalid_field", "{error}");
        assert_eq!(error["field"], field, "{error}");
    }
    let (_, unchanged) = json_request(&app, "GET", &declaration_path, &manager, None).await;
    assert!(
        unchanged["declaration"]["payment_method"].is_null(),
        "{unchanged}"
    );

    // Staff's cash counts at once: T9 fires.
    let (status, saved) = json_request(&app, "POST", &path, &manager, Some(cash.clone())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["declaration"]["payment_method"], "cash", "{saved}");
    assert_eq!(
        saved["declaration"]["payment_route_source"], "staff",
        "{saved}"
    );
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T9"]).await,
        vec![("T9".to_string(), true)]
    );
    // Saved again unchanged: no second event.
    let (status, _) = json_request(&app, "POST", &path, &manager, Some(cash)).await;
    assert_eq!(status, StatusCode::OK);

    // Corrected to a bank transfer: T9 stays recorded, no longer active.
    let (status, saved) = json_request(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({
            "payment_method": "bank_transfer",
            "account_country": "at",
            "account_holder": "  Erika   Zahler ",
            "bank_name": "Beispielbank",
            "via_third_party": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let declaration = &saved["declaration"];
    assert_eq!(declaration["payment_method"], "bank_transfer", "{saved}");
    assert_eq!(declaration["account_country"], "AT", "{saved}");
    assert_eq!(declaration["account_holder"], "Erika Zahler", "{saved}");
    assert_eq!(declaration["payment_route_source"], "staff", "{saved}");
    assert_eq!(
        stored_payer_triggers(pool, lead_id, &["T9"]).await,
        vec![("T9".to_string(), false)]
    );
    // Cash again clears the account, as on the link.
    let (status, saved) = json_request(
        &app,
        "POST",
        &path,
        &manager,
        Some(json!({ "payment_method": "cash" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert!(saved["declaration"]["account_holder"].is_null(), "{saved}");
    assert!(saved["declaration"]["bank_name"].is_null(), "{saved}");

    // A staff save of the declaration keeps staff's route and its source.
    let (status, saved) = json_request(
        &app,
        "POST",
        &declaration_path,
        &manager,
        Some(third_party_payer()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["declaration"]["payment_method"], "cash", "{saved}");
    assert_eq!(
        saved["declaration"]["payment_route_source"], "staff",
        "{saved}"
    );

    // Audited with the field names only, never a value.
    let events: Vec<Value> = sqlx::query_scalar(
        r#"SELECT jsonb_build_object('context', context, 'old', old_value, 'new', new_value)
           FROM audit_log
           WHERE action = 'lead_payer_payment_route_updated_by_staff' AND entity_id = $1
           ORDER BY id"#,
    )
    .bind(lead_id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(events.len(), 3, "{events:?}");
    assert_eq!(events[0]["context"]["fields"], json!(["payment_method"]));
    assert_eq!(
        events[1]["context"]["fields"],
        json!([
            "payment_method",
            "account_country",
            "account_holder",
            "bank_name",
            "via_third_party"
        ])
    );
    for event in &events {
        let text = event.to_string();
        assert!(
            !text.contains("Beispielbank") && !text.contains("Zahler"),
            "{text}"
        );
        assert!(
            !text.contains("\"cash\"") && !text.contains("bank_transfer"),
            "{text}"
        );
    }
}
