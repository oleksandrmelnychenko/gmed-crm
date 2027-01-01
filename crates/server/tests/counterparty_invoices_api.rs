use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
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
    let bytes = axum::body::to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn raw_request(
    app: &axum::Router,
    method: &str,
    path: &str,
    bearer: &str,
) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap();
    (status, bytes.to_vec())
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

async fn seed_provider(pool: &PgPool, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (
               name, provider_type, address_supplement, address_street, address_zip, address_city,
               address_country, email, phone, is_active
           ) VALUES ($1, 'medical', 'Haus 3, Verwaltung', 'Klinikstraße 10', '80336', 'München', 'DE', $2, '+49 89 123456', true)
           RETURNING id"#,
    )
    .bind(format!("Universitätsklinikum {tag} GmbH"))
    .bind(format!("billing-{tag}@clinic.example"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_provider_doctor(pool: &PgPool, provider_id: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO provider_doctors (
               provider_id, name, title, fachbereich, email, phone
           ) VALUES ($1, $2, 'Prof. Dr.', 'Onkologie', $3, '+49 89 654321')
           RETURNING id"#,
    )
    .bind(provider_id)
    .bind(format!("Hans Arzt {tag}"))
    .bind(format!("arzt-{tag}@clinic.example"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn ensure_issuer_tax_registration(pool: &PgPool) {
    let _ = sqlx::query(
        r#"INSERT INTO system_settings (key, value)
           VALUES ('agency_profile', $1)
           ON CONFLICT (key) DO UPDATE
           SET value = COALESCE(system_settings.value, '{}'::jsonb) || EXCLUDED.value"#,
    )
    .bind(json!({
        "name": "GMED GmbH",
        "address": "Musterstraße 1\n80331 München",
        "email": "billing@gmed.example",
        "vat_id": "DE123456789",
        "bank_iban": "DE02120300000000202051",
        "bank_holder": "GMED GmbH"
    }))
    .execute(pool)
    .await;
}

async fn seed_patient_with_portal_user(pool: &PgPool, created_by: Uuid, tag: &str) -> (Uuid, Uuid) {
    let patient_user_id = seed_user(pool, &format!("{tag}-portal"), "patient").await;
    let patient_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (
               patient_id, first_name, last_name, birth_date, gender, created_by,
               address_street, address_zip, address_city, address_country
           ) VALUES ($1, 'Max', $2, '1985-05-10'::date, 'male', $3, 'Hauptstr. 1', '80331', 'München', 'DE')
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("Patient {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)"#,
    )
    .bind(patient_id)
    .bind(patient_user_id)
    .bind(created_by)
    .execute(pool)
    .await
    .unwrap();
    (patient_id, patient_user_id)
}

#[tokio::test]
async fn counterparty_clinic_doctor_and_custom_invoices_full_lifecycle() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };
    ensure_issuer_tax_registration(&pool).await;

    let tag = unique_tag("cp-life");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let ceo_id = seed_user(&pool, &tag, "ceo").await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_auth = bearer(billing_id, "billing");
    let ceo_auth = bearer(ceo_id, "ceo");
    let pm_auth = bearer(pm_id, "patient_manager");

    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_provider_doctor(&pool, provider_id, &tag).await;
    let (_patient_id, patient_user_id) = seed_patient_with_portal_user(&pool, ceo_id, &tag).await;
    let patient_auth = bearer(patient_user_id, "patient");

    let (pm_dir_status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/recipients/directory?search={tag}"),
        &pm_auth,
        None,
    )
    .await;
    assert_eq!(pm_dir_status, StatusCode::FORBIDDEN);

    let (dir_status, dir_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/recipients/directory?search={tag}"),
        &billing_auth,
        None,
    )
    .await;
    assert_eq!(dir_status, StatusCode::OK, "{dir_body}");
    let dir_items = dir_body["items"].as_array().unwrap();
    let provider_item = dir_items
        .iter()
        .find(|item| item["entity_type"] == "provider" && item["provider_id"] == json!(provider_id))
        .unwrap_or_else(|| panic!("expected provider in directory: {dir_body}"));
    assert_eq!(provider_item["address_supplement"], "Haus 3, Verwaltung");
    assert_eq!(provider_item["address_street"], "Klinikstraße 10");
    assert!(
        dir_items.iter().any(|item| {
            item["entity_type"] == "provider_doctor"
                && item["provider_doctor_id"] == json!(doctor_id)
        }),
        "expected provider_doctor in directory: {dir_body}"
    );

    let mut lead_ids = Vec::new();
    for status in ["new", "converted", "deleted"] {
        let lead_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO leads (first_name, last_name, email, date_of_birth, legal_sex,
                                  qualification_status, compliance_status, intake_source)
               VALUES ('Lena', $1, $2, DATE '1980-05-05', 'female', $3, 'pending', 'staff_wizard')
               RETURNING id"#,
        )
        .bind(format!("Anfrage {tag}"))
        .bind(format!("lead-{status}-{tag}@example.com"))
        .bind(status)
        .fetch_one(&pool)
        .await
        .unwrap();
        lead_ids.push(lead_id);
    }
    let (lead_dir_status, lead_dir) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/recipients/directory?search={tag}"),
        &billing_auth,
        None,
    )
    .await;
    assert_eq!(lead_dir_status, StatusCode::OK, "{lead_dir}");
    let listed_leads: Vec<&Value> = lead_dir["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["entity_type"] == "lead")
        .collect();
    assert_eq!(listed_leads.len(), 1, "{lead_dir}");
    assert_eq!(listed_leads[0]["entity_id"], json!(lead_ids[0]));

    let request_id = Uuid::new_v4();
    let clinic_payload = json!({
        "request_id": request_id,
        "provider_id": provider_id,
        "payer_vat_id": "DE987654321",
        "payer_tax_number": "143/123/12345",
        "payer_buyer_reference": "04011000-12345-67",
        "currency": "EUR",
        "recipient_language": "de",
        "notes": "Kooperationsabrechnung Q4",
        "internal_note": "Nur intern sichtbar",
        "line_items": [
            {
                "description": "Patientenvermittlung und Fallkoordination",
                "service_date": "2026-12-01",
                "quantity": "2",
                "unit": "Stk.",
                "unit_price_net": "500.00",
                "vat_rate": "19",
                "vat_category": "standard"
            }
        ]
    });
    let (pm_create_status, _) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &pm_auth,
        Some(clinic_payload.clone()),
    )
    .await;
    assert_eq!(pm_create_status, StatusCode::FORBIDDEN);

    let (create_status, clinic_inv) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(clinic_payload.clone()),
    )
    .await;
    assert_eq!(create_status, StatusCode::CREATED, "{clinic_inv}");
    let clinic_invoice_id = Uuid::parse_str(clinic_inv["id"].as_str().unwrap()).unwrap();
    assert_eq!(clinic_inv["invoice_scope"], "counterparty");
    assert!(clinic_inv["patient_id"].is_null());
    assert_eq!(clinic_inv["portal_visible"], false);
    assert_eq!(clinic_inv["status"], "draft");
    assert_eq!(clinic_inv["total_net"], "1000");
    assert_eq!(clinic_inv["total_vat"], "190");
    assert_eq!(clinic_inv["total_gross"], "1190");
    assert_eq!(clinic_inv["recipient_provider_id"], json!(provider_id));
    assert_eq!(clinic_inv["payer_vat_id"], "DE987654321");
    assert_eq!(clinic_inv["payer_buyer_reference"], "04011000-12345-67");

    let (replay_status, replay_inv) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(clinic_payload),
    )
    .await;
    assert_eq!(replay_status, StatusCode::OK, "{replay_inv}");
    assert_eq!(replay_inv["id"], clinic_inv["id"]);

    let (pm_get_status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{clinic_invoice_id}"),
        &pm_auth,
        None,
    )
    .await;
    assert_eq!(pm_get_status, StatusCode::FORBIDDEN);

    let (pm_list_status, pm_list) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices?search={tag}"),
        &pm_auth,
        None,
    )
    .await;
    assert_eq!(pm_list_status, StatusCode::OK);
    assert!(
        !pm_list["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == json!(clinic_invoice_id)),
        "PatientManager must not see counterparty invoices in list"
    );

    let (ceo_get_status, ceo_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{clinic_invoice_id}"),
        &ceo_auth,
        None,
    )
    .await;
    assert_eq!(ceo_get_status, StatusCode::OK);
    assert_eq!(
        ceo_detail["line_items"][0]["vat_source"], "manual",
        "{ceo_detail}"
    );

    let (scope_list_status, scope_list) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices?scope=counterparty&search={tag}"),
        &billing_auth,
        None,
    )
    .await;
    assert_eq!(scope_list_status, StatusCode::OK);
    assert!(
        scope_list["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == json!(clinic_invoice_id))
    );

    let (me_status, me_body) =
        json_request(&app, "GET", "/api/v1/me/invoices", &patient_auth, None).await;
    assert_eq!(me_status, StatusCode::OK);
    let me_items = me_body
        .as_array()
        .or_else(|| me_body["items"].as_array())
        .cloned()
        .unwrap_or_default();
    assert!(
        !me_items
            .iter()
            .any(|row| row["id"] == json!(clinic_invoice_id))
    );

    let (vis_status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{clinic_invoice_id}/visibility"),
        &billing_auth,
        Some(json!({ "portal_visible": true })),
    )
    .await;
    assert_eq!(vis_status, StatusCode::UNPROCESSABLE_ENTITY);

    let (draft_get_status, draft_editor) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{clinic_invoice_id}/draft"),
        &billing_auth,
        None,
    )
    .await;
    assert_eq!(draft_get_status, StatusCode::OK, "{draft_editor}");
    assert_eq!(draft_editor["lines_mode"], "free_form");

    let (draft_put_status, updated_draft) = json_request(
        &app,
        "PUT",
        &format!("/api/v1/invoices/{clinic_invoice_id}/draft"),
        &billing_auth,
        Some(json!({
            "due_date": (gmed_server::app_time::today() + chrono::Duration::days(30)).to_string(),
            "notes": "Aktualisierte Kooperationsabrechnung",
            "recipient_language": "de",
            "free_form_lines": [
                {
                    "description": "Fallkoordination Klinik",
                    "service_date": "2026-12-01",
                    "quantity": "1",
                    "unit": "Pauschale",
                    "unit_price_net": "1000.00",
                    "vat_rate": "19",
                    "vat_category": "standard"
                },
                {
                    "description": "Übersetzungsleistung Befunde",
                    "service_date": "2026-12-02",
                    "quantity": "2",
                    "unit": "Std.",
                    "unit_price_net": "100.00",
                    "vat_rate": "19",
                    "vat_category": "standard"
                }
            ]
        })),
    )
    .await;
    assert_eq!(draft_put_status, StatusCode::OK, "{updated_draft}");
    assert_eq!(updated_draft["total_net"], "1200");
    assert_eq!(updated_draft["total_vat"], "228");
    assert_eq!(updated_draft["total_gross"], "1428");

    let (release_status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{clinic_invoice_id}/status"),
        &billing_auth,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(release_status, StatusCode::OK, "{released}");
    assert!(released["invoice_number"].as_str().is_some());
    assert!(released["released_at"].as_str().is_some());

    let (pdf_status, pdf_bytes) = raw_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{clinic_invoice_id}/pdf"),
        &billing_auth,
    )
    .await;
    assert_eq!(pdf_status, StatusCode::OK);
    assert!(pdf_bytes.starts_with(b"%PDF-"));

    let (xml_status, xml_bytes) = raw_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{clinic_invoice_id}/zugferd.xml"),
        &billing_auth,
    )
    .await;
    assert_eq!(xml_status, StatusCode::OK);
    let xml = String::from_utf8(xml_bytes).unwrap();
    let bt10_pos = xml
        .find("<ram:BuyerReference>04011000-12345-67</ram:BuyerReference>")
        .expect("ZUGFeRD XML must contain BT-10 BuyerReference");
    let seller_pos = xml
        .find("<ram:SellerTradeParty>")
        .expect("ZUGFeRD XML must contain SellerTradeParty");
    assert!(bt10_pos < seller_pos);
    assert!(xml.contains(r#"<ram:ID schemeID="VA">DE987654321</ram:ID>"#));

    let (fin_status, fin_body) = json_request(
        &app,
        "GET",
        "/api/v1/company-financial-position?currency=EUR",
        &ceo_auth,
        None,
    )
    .await;
    assert_eq!(fin_status, StatusCode::OK, "{fin_body}");
    assert!(
        fin_body["counterparty_balances"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["recipient_name"]
                .as_str()
                .unwrap_or_default()
                .contains(&tag)),
        "counterparty balance missing from company financials: {fin_body}"
    );

    let (pay_status, pay_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{clinic_invoice_id}/payments"),
        &billing_auth,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": "500.00",
            "payment_method": "bank_transfer",
            "received_on": gmed_server::app_time::today().to_string(),
            "payment_reference": "BANK-CP-1"
        })),
    )
    .await;
    assert_eq!(pay_status, StatusCode::CREATED, "{pay_body}");

    let (cn_status, cn_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{clinic_invoice_id}/credit-notes"),
        &billing_auth,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "issued_on": gmed_server::app_time::today().to_string(),
            "reason": "Kulanznachlass Klinik",
            "lines": [{ "line_index": 1, "amount_gross": "238.00" }]
        })),
    )
    .await;
    assert_eq!(cn_status, StatusCode::CREATED, "{cn_body}");
    let cn_id: Uuid =
        sqlx::query_scalar("SELECT id FROM invoice_credit_note_transactions WHERE invoice_id = $1")
            .bind(clinic_invoice_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let (cn_pdf_status, cn_pdf) = raw_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{clinic_invoice_id}/credit-notes/{cn_id}/pdf"),
        &billing_auth,
    )
    .await;
    assert_eq!(cn_pdf_status, StatusCode::OK);
    assert!(cn_pdf.starts_with(b"%PDF-"));

    sqlx::query("UPDATE invoices SET due_date = CURRENT_DATE - 1 WHERE id = $1")
        .bind(clinic_invoice_id)
        .execute(&pool)
        .await
        .unwrap();
    let (dun_status, dun_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{clinic_invoice_id}/dunning"),
        &billing_auth,
        Some(json!({ "level": "first", "note": "Erste Erinnerung Klinik" })),
    )
    .await;
    assert_eq!(dun_status, StatusCode::OK, "{dun_body}");
    let (dunning_id, dunned_status): (Uuid, String) = sqlx::query_as(
        r#"SELECT dunning.id, invoice.status
           FROM invoice_dunning_events dunning
           JOIN invoices invoice ON invoice.id = dunning.invoice_id
           WHERE dunning.invoice_id = $1 AND dunning.level = 'first'"#,
    )
    .bind(clinic_invoice_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(dunned_status, "overdue");
    let (dun_pdf_status, dun_pdf) = raw_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{clinic_invoice_id}/dunning/{dunning_id}/pdf"),
        &billing_auth,
    )
    .await;
    assert_eq!(dun_pdf_status, StatusCode::OK);
    assert!(dun_pdf.starts_with(b"%PDF-"));

    let (doc_create_status, doc_inv) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(json!({
            "provider_doctor_id": doctor_id,
            "currency": "EUR",
            "recipient_language": "de",
            "line_items": [
                {
                    "description": "Gutachten-Organisation",
                    "quantity": "1",
                    "unit_price_net": "300.00",
                    "vat_rate": "19",
                    "vat_category": "standard"
                }
            ]
        })),
    )
    .await;
    assert_eq!(doc_create_status, StatusCode::CREATED, "{doc_inv}");
    let doc_invoice_id = Uuid::parse_str(doc_inv["id"].as_str().unwrap()).unwrap();
    assert_eq!(doc_inv["recipient_provider_doctor_id"], json!(doctor_id));

    let (doc_rel_status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{doc_invoice_id}/status"),
        &billing_auth,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(doc_rel_status, StatusCode::OK);

    let (storno_status, storno_inv) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{doc_invoice_id}/status"),
        &billing_auth,
        Some(json!({ "status": "cancelled", "reason": "Storno Arztrechnung" })),
    )
    .await;
    assert_eq!(storno_status, StatusCode::OK, "{storno_inv}");
    let (storno_pdf_status, storno_pdf) = raw_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{doc_invoice_id}/storno/pdf"),
        &billing_auth,
    )
    .await;
    assert_eq!(storno_pdf_status, StatusCode::OK);
    assert!(storno_pdf.starts_with(b"%PDF-"));

    let (custom_a_status, custom_a) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(json!({
            "entity_type": "custom",
            "payer_contact_name": format!("Partner Alpha GmbH {tag}"),
            "payer_contact_is_organisation": true,
            "payer_address_street": "Alphaweg 1",
            "payer_address_zip": "10115",
            "payer_address_city": "Berlin",
            "payer_address_country": "DE",
            "currency": "EUR",
            "line_items": [
                {
                    "description": "Beratung A",
                    "quantity": "1",
                    "unit_price_net": "100.00",
                    "vat_rate": "0",
                    "vat_category": "exempt"
                }
            ]
        })),
    )
    .await;
    assert_eq!(custom_a_status, StatusCode::CREATED, "{custom_a}");
    let custom_a_id = Uuid::parse_str(custom_a["id"].as_str().unwrap()).unwrap();

    let (custom_b_status, custom_b) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(json!({
            "entity_type": "custom",
            "payer_contact_name": format!("Partner Beta GmbH {tag}"),
            "payer_contact_is_organisation": true,
            "payer_address_street": "Betaweg 2",
            "payer_address_zip": "20095",
            "payer_address_city": "Hamburg",
            "payer_address_country": "DE",
            "currency": "EUR",
            "line_items": [
                {
                    "description": "Beratung B",
                    "quantity": "1",
                    "unit_price_net": "100.00",
                    "vat_rate": "0",
                    "vat_category": "exempt"
                }
            ]
        })),
    )
    .await;
    assert_eq!(custom_b_status, StatusCode::CREATED, "{custom_b}");
    let custom_b_id = Uuid::parse_str(custom_b["id"].as_str().unwrap()).unwrap();

    for id in [custom_a_id, custom_b_id] {
        let (st, _) = json_request(
            &app,
            "POST",
            &format!("/api/v1/invoices/{id}/status"),
            &billing_auth,
            Some(json!({ "status": "sent" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
    }
    let (overpay_status, overpay_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{custom_a_id}/payments"),
        &billing_auth,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "accept_overpayment": true,
            "amount_gross": "150.00",
            "payment_method": "bank_transfer",
            "received_on": gmed_server::app_time::today().to_string()
        })),
    )
    .await;
    assert_eq!(overpay_status, StatusCode::CREATED, "{overpay_body}");

    let (cross_transfer_status, cross_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{custom_a_id}/credit-transfers"),
        &billing_auth,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "target_invoice_id": custom_b_id,
            "amount_gross": "50.00",
            "note": "Cross-recipient must fail"
        })),
    )
    .await;
    assert_eq!(
        cross_transfer_status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{cross_body}"
    );
    assert_eq!(
        cross_body["error"], "credit_transfer_other_person",
        "{cross_body}"
    );
}

#[tokio::test]
async fn counterparty_invoice_names_an_order_and_counts_in_its_margin() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    ensure_issuer_tax_registration(&pool).await;

    let tag = unique_tag("cp-order");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let billing_auth = bearer(billing_id, "billing");
    let pm_auth = bearer(pm_id, "patient_manager");
    let provider_id = seed_provider(&pool, &tag).await;
    let (patient_id, _patient_user_id) = seed_patient_with_portal_user(&pool, admin_id, &tag).await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(pm_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let order_number = format!("ORD-CP-{tag}");
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(&order_number)
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let patient_invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status,
               total_net, total_vat, total_gross, line_items, created_by
           ) VALUES ($1, $2, $3, 'final', 'sent', 100, 19, 119, '[]', $4)
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-CP-{tag}"))
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let economics_path = format!("/api/v1/orders/{order_id}/economics");
    let (baseline_status, baseline) =
        json_request(&app, "GET", &economics_path, &billing_auth, None).await;
    assert_eq!(baseline_status, StatusCode::OK, "{baseline}");
    assert_eq!(baseline["actual"]["recognized_revenue_net"], "100");
    assert_eq!(baseline["actual"]["margin_net"], "100");
    assert_eq!(baseline["counterparty_income"]["revenue_net"], "0");
    assert_eq!(baseline["counterparty_income"]["invoices"], json!([]));

    let clinic_line = |description: &str, price: &str| {
        json!({
            "description": description,
            "service_date": "2026-12-01",
            "quantity": "1",
            "unit": "Pauschale",
            "unit_price_net": price,
            "vat_rate": "19",
            "vat_category": "standard"
        })
    };

    let (unknown_status, unknown_body) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(json!({
            "provider_id": provider_id,
            "currency": "EUR",
            "related_order_id": Uuid::new_v4(),
            "line_items": [clinic_line("Fallkoordination", "1000.00")]
        })),
    )
    .await;
    assert_eq!(
        unknown_status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{unknown_body}"
    );

    let (create_status, linked) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(json!({
            "provider_id": provider_id,
            "currency": "EUR",
            "related_order_id": order_id,
            "line_items": [clinic_line("Fallkoordination", "1000.00")]
        })),
    )
    .await;
    assert_eq!(create_status, StatusCode::CREATED, "{linked}");
    let linked_id = Uuid::parse_str(linked["id"].as_str().unwrap()).unwrap();
    assert_eq!(linked["related_order_id"], json!(order_id));
    assert_eq!(linked["related_order_number"], json!(order_number));
    assert_eq!(linked["related_order_patient_id"], json!(patient_id));
    assert!(linked["order_id"].is_null(), "{linked}");
    assert!(linked["patient_id"].is_null(), "{linked}");

    let (list_status, list) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices?scope=counterparty&search={order_number}"),
        &billing_auth,
        None,
    )
    .await;
    assert_eq!(list_status, StatusCode::OK, "{list}");
    let listed = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(linked_id))
        .unwrap_or_else(|| panic!("linked invoice is found by the order number: {list}"));
    assert_eq!(listed["related_order_number"], json!(order_number));
    let (order_list_status, order_list) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices?order_id={order_id}"),
        &billing_auth,
        None,
    )
    .await;
    assert_eq!(order_list_status, StatusCode::OK, "{order_list}");
    assert!(
        !order_list["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == json!(linked_id)),
        "{order_list}"
    );

    let (draft_status, draft_economics) =
        json_request(&app, "GET", &economics_path, &billing_auth, None).await;
    assert_eq!(draft_status, StatusCode::OK, "{draft_economics}");
    assert_eq!(draft_economics["counterparty_income"]["revenue_net"], "0");
    assert_eq!(draft_economics["actual"]["margin_net"], "100");

    let (release_status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{linked_id}/status"),
        &billing_auth,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(release_status, StatusCode::OK, "{released}");

    let (issued_status, issued) =
        json_request(&app, "GET", &economics_path, &billing_auth, None).await;
    assert_eq!(issued_status, StatusCode::OK, "{issued}");
    let income = &issued["counterparty_income"];
    assert_eq!(income["revenue_net"], "1000", "{issued}");
    assert_eq!(income["revenue_vat"], "190");
    assert_eq!(income["revenue_gross"], "1190");
    assert_eq!(income["outstanding_gross"], "1190");
    assert_eq!(income["invoices"].as_array().unwrap().len(), 1);
    assert_eq!(income["invoices"][0]["id"], json!(linked_id));
    assert_eq!(income["invoices"][0]["counted"], true);
    assert_eq!(
        income["invoices"][0]["invoice_number"],
        released["invoice_number"]
    );
    assert_eq!(issued["actual"]["margin_net"], "1100");
    assert_eq!(issued["actual"]["margin_percent"], "100");
    let without_margin = |economics: &Value| {
        let mut actual = economics["actual"].as_object().unwrap().clone();
        actual.remove("margin_net");
        actual.remove("margin_percent");
        actual
    };
    assert_eq!(without_margin(&issued), without_margin(&baseline));
    assert_eq!(issued["warnings"], baseline["warnings"], "{issued}");
    assert_eq!(issued["planned"], baseline["planned"], "{issued}");

    let (credit_status, credit_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{linked_id}/credit-notes"),
        &billing_auth,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "issued_on": gmed_server::app_time::today().to_string(),
            "reason": "Kulanznachlass Klinik",
            "lines": [{ "line_index": 0, "amount_gross": "238.00" }]
        })),
    )
    .await;
    assert_eq!(credit_status, StatusCode::CREATED, "{credit_body}");
    let (credited_status, credited) =
        json_request(&app, "GET", &economics_path, &billing_auth, None).await;
    assert_eq!(credited_status, StatusCode::OK, "{credited}");
    assert_eq!(credited["counterparty_income"]["revenue_net"], "800");
    assert_eq!(credited["counterparty_income"]["revenue_gross"], "952");
    assert_eq!(credited["counterparty_income"]["outstanding_gross"], "952");
    assert_eq!(credited["actual"]["margin_net"], "900");

    let (pm_status, pm_economics) =
        json_request(&app, "GET", &economics_path, &pm_auth, None).await;
    assert_eq!(pm_status, StatusCode::OK, "{pm_economics}");
    assert!(
        pm_economics["counterparty_income"].is_null(),
        "{pm_economics}"
    );
    assert!(
        pm_economics["actual"]["margin_net"].is_null(),
        "{pm_economics}"
    );
    assert_eq!(pm_economics["actual"]["recognized_revenue_net"], "100");

    let link_path = format!("/api/v1/invoices/{linked_id}/related-order");
    let (pm_link_status, _) = json_request(
        &app,
        "PUT",
        &link_path,
        &pm_auth,
        Some(json!({ "related_order_id": null })),
    )
    .await;
    assert_eq!(pm_link_status, StatusCode::FORBIDDEN);
    let (bad_link_status, bad_link) = json_request(
        &app,
        "PUT",
        &link_path,
        &billing_auth,
        Some(json!({ "related_order_id": Uuid::new_v4() })),
    )
    .await;
    assert_eq!(
        bad_link_status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{bad_link}"
    );
    let (unlink_status, unlinked) = json_request(
        &app,
        "PUT",
        &link_path,
        &billing_auth,
        Some(json!({ "related_order_id": null })),
    )
    .await;
    assert_eq!(unlink_status, StatusCode::OK, "{unlinked}");
    assert!(unlinked["related_order_id"].is_null(), "{unlinked}");
    assert!(unlinked["related_order_number"].is_null(), "{unlinked}");
    let (unlinked_status, unlinked_economics) =
        json_request(&app, "GET", &economics_path, &billing_auth, None).await;
    assert_eq!(unlinked_status, StatusCode::OK, "{unlinked_economics}");
    assert_eq!(
        unlinked_economics["counterparty_income"]["revenue_net"],
        "0"
    );
    assert_eq!(unlinked_economics["actual"]["margin_net"], "100");

    let (relink_status, relinked) = json_request(
        &app,
        "PUT",
        &link_path,
        &billing_auth,
        Some(json!({ "related_order_id": order_id })),
    )
    .await;
    assert_eq!(relink_status, StatusCode::OK, "{relinked}");
    assert_eq!(relinked["related_order_number"], json!(order_number));
    let link_audits: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM audit_log
           WHERE action = 'update_counterparty_invoice_order_link' AND entity_id = $1"#,
    )
    .bind(linked_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(link_audits, 2);

    let (patient_link_status, patient_link) = json_request(
        &app,
        "PUT",
        &format!("/api/v1/invoices/{patient_invoice_id}/related-order"),
        &billing_auth,
        Some(json!({ "related_order_id": order_id })),
    )
    .await;
    assert_eq!(
        patient_link_status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{patient_link}"
    );
    let refused = sqlx::query("UPDATE invoices SET related_order_id = $2 WHERE id = $1")
        .bind(patient_invoice_id)
        .bind(order_id)
        .execute(&pool)
        .await;
    assert!(refused.is_err(), "the database refuses the link too");

    let (usd_status, usd_invoice) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(json!({
            "provider_id": provider_id,
            "currency": "USD",
            "related_order_id": order_id,
            "line_items": [clinic_line("Consulting", "400.00")]
        })),
    )
    .await;
    assert_eq!(usd_status, StatusCode::CREATED, "{usd_invoice}");
    let usd_id = Uuid::parse_str(usd_invoice["id"].as_str().unwrap()).unwrap();
    let (usd_release_status, usd_released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{usd_id}/status"),
        &billing_auth,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(usd_release_status, StatusCode::OK, "{usd_released}");
    let (mixed_status, mixed) =
        json_request(&app, "GET", &economics_path, &billing_auth, None).await;
    assert_eq!(mixed_status, StatusCode::OK, "{mixed}");
    assert_eq!(mixed["counterparty_income"]["revenue_net"], "800");
    assert_eq!(mixed["actual"]["margin_net"], "900");
    let usd_row = mixed["counterparty_income"]["invoices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(usd_id))
        .unwrap_or_else(|| panic!("the other-currency invoice is listed: {mixed}"));
    assert_eq!(usd_row["counted"], false);
    assert_eq!(usd_row["currency"], "USD");
    assert!(
        mixed["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| warning == "counterparty_invoice_currency_mismatch"),
        "{mixed}"
    );
    let (pm_mixed_status, pm_mixed) =
        json_request(&app, "GET", &economics_path, &pm_auth, None).await;
    assert_eq!(pm_mixed_status, StatusCode::OK, "{pm_mixed}");
    assert!(
        !pm_mixed["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| warning == "counterparty_invoice_currency_mismatch"),
        "{pm_mixed}"
    );
}

#[tokio::test]
async fn counterparty_invoice_passthrough_lines_stay_out_of_the_order_margin() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    ensure_issuer_tax_registration(&pool).await;

    let tag = unique_tag("cp-passthrough");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_auth = bearer(billing_id, "billing");
    let provider_id = seed_provider(&pool, &tag).await;
    let (patient_id, _patient_user_id) = seed_patient_with_portal_user(&pool, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-CPT-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO invoices (
               order_id, patient_id, invoice_number, invoice_type, status,
               total_net, total_vat, total_gross, line_items, created_by
           ) VALUES ($1, $2, $3, 'final', 'sent', 100, 19, 119, '[]', $4)"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-CPT-{tag}"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (create_status, created) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(json!({
            "provider_id": provider_id,
            "currency": "EUR",
            "related_order_id": order_id,
            "line_items": [
                {
                    "description": "Fallkoordination",
                    "service_date": "2026-12-01",
                    "quantity": "1",
                    "unit": "Pauschale",
                    "unit_price_net": "190.00",
                    "vat_rate": "19",
                    "vat_category": "standard"
                },
                {
                    "description": "Hotelkosten",
                    "service_date": "2026-12-01",
                    "quantity": "1",
                    "unit": "Pauschale",
                    "unit_price_net": "200.00",
                    "vat_rate": "0",
                    "vat_category": "pass_through"
                }
            ]
        })),
    )
    .await;
    assert_eq!(create_status, StatusCode::CREATED, "{created}");
    let invoice_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    let (release_status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_auth,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(release_status, StatusCode::OK, "{released}");

    let economics_path = format!("/api/v1/orders/{order_id}/economics");
    let (status, issued) = json_request(&app, "GET", &economics_path, &billing_auth, None).await;
    assert_eq!(status, StatusCode::OK, "{issued}");
    let income = &issued["counterparty_income"];
    assert_eq!(income["revenue_net"], "390", "{issued}");
    assert_eq!(income["passthrough_revenue_net"], "200");
    assert_eq!(income["agency_revenue_net"], "190");
    assert_eq!(income["invoices"][0]["passthrough_revenue_net"], "200");
    assert_eq!(issued["actual"]["margin_net"], "290", "{issued}");
    assert_eq!(issued["actual"]["margin_percent"], "100");

    let (credit_status, credit_body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/credit-notes"),
        &billing_auth,
        Some(json!({
            "request_id": Uuid::new_v4(),
            "issued_on": gmed_server::app_time::today().to_string(),
            "reason": "Hotel günstiger als geplant",
            "lines": [{ "line_index": 1, "amount_gross": "50.00" }]
        })),
    )
    .await;
    assert_eq!(credit_status, StatusCode::CREATED, "{credit_body}");
    let (status, credited) = json_request(&app, "GET", &economics_path, &billing_auth, None).await;
    assert_eq!(status, StatusCode::OK, "{credited}");
    assert_eq!(credited["counterparty_income"]["revenue_net"], "340");
    assert_eq!(
        credited["counterparty_income"]["passthrough_revenue_net"],
        "150"
    );
    assert_eq!(credited["counterparty_income"]["agency_revenue_net"], "190");
    assert_eq!(credited["actual"]["margin_net"], "290", "{credited}");
}

#[tokio::test]
async fn counterparty_invoice_cash_is_booked_on_its_order() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    ensure_issuer_tax_registration(&pool).await;

    let tag = unique_tag("cp-cash-order");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let billing_auth = bearer(billing_id, "billing");
    let provider_id = seed_provider(&pool, &tag).await;
    let (patient_id, _patient_user_id) = seed_patient_with_portal_user(&pool, admin_id, &tag).await;
    let order_number = format!("ORD-CPC-{tag}");
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(&order_number)
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (create_status, created) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(json!({
            "provider_id": provider_id,
            "currency": "EUR",
            "related_order_id": order_id,
            "line_items": [{
                "description": "Fallkoordination",
                "service_date": "2026-12-01",
                "quantity": "1",
                "unit": "Pauschale",
                "unit_price_net": "100.00",
                "vat_rate": "19",
                "vat_category": "standard"
            }]
        })),
    )
    .await;
    assert_eq!(create_status, StatusCode::CREATED, "{created}");
    let invoice_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    let (release_status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_auth,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(release_status, StatusCode::OK, "{released}");

    let pay = |amount: &'static str| {
        json!({
            "request_id": Uuid::new_v4(),
            "amount_gross": amount,
            "payment_method": "bank_transfer",
            "received_on": gmed_server::app_time::today().to_string(),
        })
    };
    let (pay_status, paid) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/payments"),
        &billing_auth,
        Some(pay("119.00")),
    )
    .await;
    assert_eq!(pay_status, StatusCode::CREATED, "{paid}");
    let payment_id = Uuid::parse_str(paid["payment_transaction_id"].as_str().unwrap()).unwrap();
    let entry_orders = |transaction_id: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>)>(
                r#"SELECT order_id, patient_id FROM accounting_entries
                   WHERE source_invoice_payment_transaction_id = $1"#,
            )
            .bind(transaction_id)
            .fetch_all(&pool)
            .await
            .unwrap()
        }
    };
    let payment_entries = entry_orders(payment_id).await;
    assert!(!payment_entries.is_empty());
    assert!(
        payment_entries
            .iter()
            .all(|(order, patient)| *order == Some(order_id) && patient.is_none()),
        "{payment_entries:?}"
    );

    let (ledger_status, ledger) = json_request(
        &app,
        "GET",
        &format!(
            "/api/v1/invoices/accounting-ledger?year={}&currency=EUR",
            chrono::Datelike::year(&gmed_server::app_time::today())
        ),
        &billing_auth,
        None,
    )
    .await;
    assert_eq!(ledger_status, StatusCode::OK, "{ledger}");
    let ledger_rows: Vec<&Value> = ledger["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["invoice_id"] == json!(invoice_id))
        .collect();
    assert!(!ledger_rows.is_empty(), "{ledger}");
    assert!(
        ledger_rows
            .iter()
            .all(|row| row["order_number"] == json!(order_number)),
        "{ledger_rows:?}"
    );

    let (unlink_status, unlinked) = json_request(
        &app,
        "PUT",
        &format!("/api/v1/invoices/{invoice_id}/related-order"),
        &billing_auth,
        Some(json!({ "related_order_id": null })),
    )
    .await;
    assert_eq!(unlink_status, StatusCode::OK, "{unlinked}");
    let (reverse_status, reversed) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/payments/{payment_id}/reversal"),
        &billing_auth,
        Some(json!({ "note": "Falsche Rechnung" })),
    )
    .await;
    assert_eq!(reverse_status, StatusCode::OK, "{reversed}");
    let reversal_id =
        Uuid::parse_str(reversed["reversal_transaction_id"].as_str().unwrap()).unwrap();
    let reversal_entries = entry_orders(reversal_id).await;
    assert_eq!(reversal_entries.len(), payment_entries.len());
    assert!(
        reversal_entries
            .iter()
            .all(|(order, _)| *order == Some(order_id)),
        "{reversal_entries:?}"
    );
    let order_balance: rust_decimal::Decimal = sqlx::query_scalar(
        r#"SELECT COALESCE(SUM(amount_gross), 0) FROM accounting_entries
           WHERE source_invoice_id = $1 AND order_id = $2"#,
    )
    .bind(invoice_id)
    .bind(order_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(order_balance, rust_decimal::Decimal::ZERO);

    let (repay_status, repaid) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/payments"),
        &billing_auth,
        Some(pay("119.00")),
    )
    .await;
    assert_eq!(repay_status, StatusCode::CREATED, "{repaid}");
    let repayment_id = Uuid::parse_str(repaid["payment_transaction_id"].as_str().unwrap()).unwrap();
    let repayment_entries = entry_orders(repayment_id).await;
    assert!(!repayment_entries.is_empty());
    assert!(
        repayment_entries.iter().all(|(order, _)| order.is_none()),
        "{repayment_entries:?}"
    );
}

#[tokio::test]
async fn counterparty_invoice_without_an_amount_is_not_released() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };
    ensure_issuer_tax_registration(&pool).await;
    let tag = unique_tag("cp-zero");
    let billing_auth = bearer(seed_user(&pool, &tag, "billing").await, "billing");
    let provider_id = seed_provider(&pool, &tag).await;

    let line = |price: &str| {
        json!({
            "provider_id": provider_id,
            "currency": "EUR",
            "line_items": [{
                "description": "Fallbesprechung",
                "quantity": "1",
                "unit_price_net": price,
                "vat_rate": "19",
                "vat_category": "standard"
            }]
        })
    };
    let (create_status, draft) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(line("0.00")),
    )
    .await;
    assert_eq!(create_status, StatusCode::CREATED, "{draft}");
    let invoice_id = Uuid::parse_str(draft["id"].as_str().unwrap()).unwrap();

    let (release_status, refused) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_auth,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(
        release_status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{refused}"
    );
    assert_eq!(refused["error"], "counterparty_invoice_zero_total");
    let (status, number, released): (String, Option<String>, bool) = sqlx::query_as(
        "SELECT status, invoice_number, released_at IS NOT NULL FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "draft");
    assert!(number.is_none(), "{number:?}");
    assert!(!released);

    let (priced_status, priced) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(line("10.00")),
    )
    .await;
    assert_eq!(priced_status, StatusCode::CREATED, "{priced}");
    let (priced_release_status, priced_released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{}/status", priced["id"].as_str().unwrap()),
        &billing_auth,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(priced_release_status, StatusCode::OK, "{priced_released}");
    assert_eq!(priced_released["status"], "sent");
}

#[tokio::test]
async fn ukrainian_is_no_document_language_but_a_stored_one_still_loads() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };
    ensure_issuer_tax_registration(&pool).await;
    let tag = unique_tag("cp-uk");
    let billing_auth = bearer(seed_user(&pool, &tag, "billing").await, "billing");
    let provider_id = seed_provider(&pool, &tag).await;
    let payload = |language: &str| {
        json!({
            "provider_id": provider_id,
            "currency": "EUR",
            "recipient_language": language,
            "line_items": [{
                "description": "Fallkoordination",
                "quantity": "1",
                "unit_price_net": "100.00",
                "vat_rate": "19",
                "vat_category": "standard"
            }]
        })
    };

    let (refused_status, refused) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(payload("uk")),
    )
    .await;
    assert_eq!(
        refused_status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{refused}"
    );
    assert!(
        refused.to_string().contains("recipient_language"),
        "{refused}"
    );

    let (create_status, draft) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(payload("en")),
    )
    .await;
    assert_eq!(create_status, StatusCode::CREATED, "{draft}");
    let invoice_id = Uuid::parse_str(draft["id"].as_str().unwrap()).unwrap();

    let (put_status, put_body) = json_request(
        &app,
        "PUT",
        &format!("/api/v1/invoices/{invoice_id}/draft"),
        &billing_auth,
        Some(json!({ "due_date": null, "notes": null, "recipient_language": "uk" })),
    )
    .await;
    assert_eq!(put_status, StatusCode::UNPROCESSABLE_ENTITY, "{put_body}");
    assert!(
        put_body.to_string().contains("recipient_language"),
        "{put_body}"
    );

    sqlx::query("UPDATE invoices SET recipient_language = 'uk' WHERE id = $1")
        .bind(invoice_id)
        .execute(&pool)
        .await
        .unwrap();
    let (editor_status, editor) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/draft"),
        &billing_auth,
        None,
    )
    .await;
    assert_eq!(editor_status, StatusCode::OK, "{editor}");
    assert_eq!(editor["recipient_language"], "uk");
    let (preview_status, preview) = raw_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}/pdf"),
        &billing_auth,
    )
    .await;
    assert_eq!(preview_status, StatusCode::OK);
    let text = pdf_extract::extract_text_from_mem(&preview).unwrap();
    assert!(text.contains("Rechnungsempfänger"), "{text}");
    assert!(
        !text.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)),
        "{text}"
    );

    let (release_status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{invoice_id}/status"),
        &billing_auth,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(release_status, StatusCode::OK, "{released}");
    let stored_language: String = sqlx::query_scalar(
        "SELECT document_language FROM invoice_documents WHERE invoice_id = $1 AND document_kind = 'invoice'",
    )
    .bind(invoice_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored_language, "de");
}

#[tokio::test]
async fn an_empty_body_keeps_the_order_link_and_the_internal_note() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    ensure_issuer_tax_registration(&pool).await;
    let tag = unique_tag("cp-partial");
    let billing_auth = bearer(seed_user(&pool, &tag, "billing").await, "billing");
    let provider_id = seed_provider(&pool, &tag).await;
    let (patient_id, _patient_user_id) = seed_patient_with_portal_user(&pool, admin_id, &tag).await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-CP-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (create_status, created) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(json!({
            "provider_id": provider_id,
            "currency": "EUR",
            "related_order_id": order_id,
            "internal_note": "Rückfrage bei der Klinik",
            "line_items": [{
                "description": "Fallkoordination",
                "quantity": "1",
                "unit_price_net": "100.00",
                "vat_rate": "19",
                "vat_category": "standard"
            }]
        })),
    )
    .await;
    assert_eq!(create_status, StatusCode::CREATED, "{created}");
    let invoice_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    let stored = || {
        let pool = pool.clone();
        async move {
            sqlx::query_as::<_, (Option<Uuid>, Option<String>)>(
                "SELECT related_order_id, internal_note FROM invoices WHERE id = $1",
            )
            .bind(invoice_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let audits = || {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                r#"SELECT COUNT(*) FROM audit_log
                   WHERE entity_id = $1
                     AND action IN ('update_invoice_internal_note', 'update_counterparty_invoice_order_link')"#,
            )
            .bind(invoice_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(audits().await, 0);

    let link_path = format!("/api/v1/invoices/{invoice_id}/related-order");
    let note_path = format!("/api/v1/invoices/{invoice_id}/internal-note");
    let (link_status, _) =
        json_request(&app, "PUT", &link_path, &billing_auth, Some(json!({}))).await;
    assert_eq!(link_status, StatusCode::UNPROCESSABLE_ENTITY);
    let (note_status, _) =
        json_request(&app, "POST", &note_path, &billing_auth, Some(json!({}))).await;
    assert_eq!(note_status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        stored().await,
        (Some(order_id), Some("Rückfrage bei der Klinik".to_string()))
    );
    assert_eq!(audits().await, 0, "nothing changed, nothing audited");

    let (unlink_status, unlinked) = json_request(
        &app,
        "PUT",
        &link_path,
        &billing_auth,
        Some(json!({ "related_order_id": null })),
    )
    .await;
    assert_eq!(unlink_status, StatusCode::OK, "{unlinked}");
    let (clear_status, cleared) = json_request(
        &app,
        "POST",
        &note_path,
        &billing_auth,
        Some(json!({ "internal_note": null })),
    )
    .await;
    assert_eq!(clear_status, StatusCode::OK, "{cleared}");
    assert_eq!(stored().await, (None, None));
    assert_eq!(audits().await, 2);
}

#[tokio::test]
async fn recipient_search_finds_doctors_and_patients_by_title() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("cp-title");
    let billing_auth = bearer(seed_user(&pool, &tag, "billing").await, "billing");
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_provider_doctor(&pool, provider_id, &tag).await;
    let (patient_id, _patient_user_id) = seed_patient_with_portal_user(&pool, admin_id, &tag).await;
    sqlx::query("UPDATE patients SET title = 'Dr.' WHERE id = $1")
        .bind(patient_id)
        .execute(&pool)
        .await
        .unwrap();

    let search = |query: String| {
        let app = app.clone();
        let auth = billing_auth.clone();
        async move {
            let (status, body) = json_request(
                &app,
                "GET",
                &format!(
                    "/api/v1/invoices/recipients/directory?search={}",
                    query.replace(' ', "%20")
                ),
                &auth,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body["items"].as_array().unwrap().clone()
        }
    };
    for query in [
        format!("Dr Hans Arzt {tag}"),
        format!("Dr. Hans Arzt {tag}"),
        format!("Prof. Dr. Hans Arzt {tag}"),
    ] {
        let items = search(query.clone()).await;
        assert!(
            items
                .iter()
                .any(|item| item["provider_doctor_id"] == json!(doctor_id)),
            "{query}: {items:?}"
        );
    }
    for query in [
        format!("Dr Max Patient {tag}"),
        format!("Dr. Max Patient {tag}"),
    ] {
        let items = search(query.clone()).await;
        assert!(
            items
                .iter()
                .any(|item| item["payer_patient_id"] == json!(patient_id)),
            "{query}: {items:?}"
        );
    }
}

#[tokio::test]
async fn doctor_recipient_is_addressed_at_the_clinic() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };
    ensure_issuer_tax_registration(&pool).await;
    let tag = unique_tag("cp-clinic");
    let billing_auth = bearer(seed_user(&pool, &tag, "billing").await, "billing");
    let provider_id = seed_provider(&pool, &tag).await;
    let doctor_id = seed_provider_doctor(&pool, provider_id, &tag).await;
    let clinic = format!("Universitätsklinikum {tag} GmbH");

    let (dir_status, dir_body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/recipients/directory?search=Hans%20Arzt%20{tag}&entity_type=provider_doctor"),
        &billing_auth,
        None,
    )
    .await;
    assert_eq!(dir_status, StatusCode::OK, "{dir_body}");
    let doctor = dir_body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["provider_doctor_id"] == json!(doctor_id))
        .unwrap_or_else(|| panic!("doctor not listed: {dir_body}"))
        .clone();
    assert_eq!(
        doctor["address_supplement"],
        json!(format!("{clinic}, Haus 3, Verwaltung"))
    );

    let (create_status, created) = json_request(
        &app,
        "POST",
        "/api/v1/invoices",
        &billing_auth,
        Some(json!({
            "provider_doctor_id": doctor_id,
            "entity_type": "provider_doctor",
            "entity_id": doctor_id,
            "payer_contact_name": doctor["display_name"],
            "payer_contact_is_organisation": false,
            "payer_address_supplement": doctor["address_supplement"],
            "payer_address_street": doctor["address_street"],
            "payer_address_zip": doctor["address_zip"],
            "payer_address_city": doctor["address_city"],
            "payer_address_country": doctor["address_country"],
            "currency": "EUR",
            "line_items": [{
                "description": "Gutachten-Organisation",
                "quantity": "1",
                "unit_price_net": "300.00",
                "vat_rate": "19",
                "vat_category": "standard"
            }]
        })),
    )
    .await;
    assert_eq!(create_status, StatusCode::CREATED, "{created}");
    let (release_status, released) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/invoices/{}/status",
            created["id"].as_str().unwrap()
        ),
        &billing_auth,
        Some(json!({ "status": "sent" })),
    )
    .await;
    assert_eq!(release_status, StatusCode::OK, "{released}");
    assert_eq!(
        released["recipient"]["address_supplement"],
        json!(format!("{clinic}, Haus 3, Verwaltung")),
        "{released}"
    );
    assert_eq!(released["recipient"]["street"], "Klinikstraße 10");
}

fn balance(summary: &Value) -> Option<f64> {
    summary["summary"]["credit_balance"]
        .as_str()?
        .parse::<f64>()
        .ok()
        .map(f64::abs)
}

/// A client sent 10 000 € two months ago, before there was an order. The invoice
/// closes it: services, what clinics were paid, the day the money came, the rest.
#[tokio::test]
async fn an_old_prepayment_without_an_order_is_closed_by_a_free_invoice() {
    let Some((app, pool, _admin_id)) = test_context().await else {
        return;
    };
    ensure_issuer_tax_registration(&pool).await;
    let tag = unique_tag("cp-prepaid");
    let billing_id = seed_user(&pool, &tag, "billing").await;
    let ceo_id = seed_user(&pool, &tag, "ceo").await;
    let billing_auth = bearer(billing_id, "billing");
    let (patient_id, _) = seed_patient_with_portal_user(&pool, ceo_id, &tag).await;
    let today = gmed_server::app_time::today();
    let arrived = today - chrono::Duration::days(61);
    let payload = |received_on: String, amount: &str| {
        json!({
            "payer_patient_id": patient_id, "entity_type": "patient",
            "payer_contact_name": format!("Max Muster {tag}"),
            "payer_contact_is_organisation": false,
            "payer_address_street": "Musterweg 1", "payer_address_zip": "10115",
            "payer_address_city": "Berlin", "payer_address_country": "DE",
            "currency": "EUR",
            "payment_received": {
                "received_on": received_on, "amount_gross": amount,
                "payment_method": "bank_transfer"
            },
            "line_items": [
                { "description": "Koordination", "quantity": "1", "unit_price_net": "2000.00",
                  "vat_rate": "19", "vat_category": "standard" },
                { "description": "Klinikkosten", "quantity": "1", "unit_price_net": "7120.00",
                  "vat_rate": "0", "vat_category": "pass_through" }
            ]
        })
    };
    let create = async |body: Value| {
        json_request(&app, "POST", "/api/v1/invoices", &billing_auth, Some(body)).await
    };
    for (day, amount) in [
        ((today + chrono::Duration::days(1)).to_string(), "10000.00"),
        (arrived.to_string(), "0"),
    ] {
        let (status, body) = create(payload(day, amount)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }

    let (status, draft) = create(payload(arrived.to_string(), "10000.00")).await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    assert_eq!(draft["total_gross"], "9500");
    assert_eq!(draft["invoice_scope"], "patient");
    assert_eq!(draft["patient_id"], json!(patient_id));
    assert_eq!(
        draft["payment_received"]["received_on"],
        arrived.to_string()
    );
    let id = draft["id"].as_str().expect("invoice id").to_string();

    let (status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{id}/status"),
        &billing_auth,
        Some(json!({ "status": "sent", "confirm_overpayment": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released}");
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{id}"),
        &billing_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["status"], "paid", "{detail}");
    assert_eq!(detail["balance_due"], "0", "{detail}");
    let summary = async || {
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/patients/{patient_id}/account-statement"),
            &billing_auth,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    };
    let with_rest = summary().await;
    let booked: (chrono::NaiveDate, rust_decimal::Decimal) = sqlx::query_as(
        "SELECT received_on, amount_gross FROM invoice_payment_transactions
          WHERE invoice_id = $1::uuid AND transaction_type = 'payment'",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .expect("payment");
    assert_eq!(booked, (arrived, rust_decimal::Decimal::from(10_000)));

    let (status, refund) = json_request(
        &app,
        "POST",
        &format!("/api/v1/invoices/{id}/refunds"),
        &billing_auth,
        Some(json!({
            "request_id": Uuid::new_v4(), "amount_gross": "500.00",
            "payment_method": "bank_transfer", "refunded_on": today.to_string(),
            "reason": "Restguthaben"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{refund}");
    let settled = summary().await;
    assert_eq!(balance(&with_rest), Some(500.0), "{with_rest}");
    assert_eq!(
        with_rest["summary"]["balance_side"], "credit",
        "{with_rest}"
    );
    assert_eq!(balance(&settled), Some(0.0), "{settled}");
}
