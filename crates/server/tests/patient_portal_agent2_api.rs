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
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(match body {
            Some(v) => Body::from(serde_json::to_vec(&v).unwrap()),
            None => Body::empty(),
        })
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    (status, value)
}

fn auth_header_for(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

fn unique_tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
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
    let patient_id = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, $2, $3, '1990-01-01', 'diverse', $4)
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("First {tag}"))
    .bind(format!("Last {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap();
    support::seed_active_portal_subscription(pool, patient_id, created_by).await;
    patient_id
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

async fn seed_order(pool: &PgPool, patient_id: Uuid, created_by: Uuid, tag: &str) -> Uuid {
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

async fn seed_document(
    pool: &PgPool,
    patient_id: Uuid,
    uploaded_by: Uuid,
    title: &str,
    visibility: &str,
) -> Uuid {
    let document_id = Uuid::new_v4();
    sqlx::query_scalar(
        r#"INSERT INTO documents (
                id, patient_id, auto_name, original_filename, art, category,
                status, visibility, is_medical, mime_type, uploaded_by,
                version_root_document_id
           ) VALUES (
                $1, $2, $3, $4, 'medical_report', 'medical_report',
                'active', $5, true, 'application/pdf', $6,
                $1
           )
           RETURNING id"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(title)
    .bind(format!("{title}.pdf"))
    .bind(visibility)
    .bind(uploaded_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Gives a metadata-only document row a stored synthetic file.
async fn store_synthetic_file(pool: &PgPool, document_id: Uuid) {
    let storage_key = format!("{document_id}_synthetic.pdf");
    std::fs::create_dir_all("uploads/documents").unwrap();
    std::fs::write(
        std::path::Path::new("uploads/documents").join(&storage_key),
        b"%PDF-1.4 synthetic",
    )
    .unwrap();
    sqlx::query("UPDATE documents SET storage_key = $2, file_size = 18 WHERE id = $1")
        .bind(document_id)
        .bind(&storage_key)
        .execute(pool)
        .await
        .unwrap();
}

async fn share_document_with_user(
    pool: &PgPool,
    document_id: Uuid,
    user_id: Uuid,
    shared_by: Uuid,
) {
    sqlx::query(
        r#"INSERT INTO document_shares (
                document_id, shared_with_user_id, shared_by, channel, requires_confirmation
           ) VALUES ($1, $2, $3, 'patient_portal', true)"#,
    )
    .bind(document_id)
    .bind(user_id)
    .bind(shared_by)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn patient_sees_only_portal_visible_recommendations_and_can_decide() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("agent2-rec");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;

    let pm_auth = auth_header_for(pm_id, "patient_manager");
    let patient_auth = auth_header_for(patient_user_id, "patient");

    let (status, visible) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/recommendations"),
        &pm_auth,
        Some(json!({
            "title": "Book cardiology follow-up",
            "recommendation_type": "follow_up",
            "source_order_id": order_id,
            "portal_visible": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{visible}");
    let recommendation_id = visible["id"].as_str().expect("recommendation id");

    let (status, hidden) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/recommendations"),
        &pm_auth,
        Some(json!({
            "title": "Internal staff-only note",
            "recommendation_type": "other",
            "portal_visible": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{hidden}");

    let (status, list) = json_request(
        &app,
        "GET",
        "/api/v1/me/recommendations",
        &patient_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let rows = list.as_array().expect("recommendation list");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["title"], "Book cardiology follow-up");
    assert_eq!(rows[0]["source_order_id"], json!(order_id));
    assert!(
        rows[0]["source_order_number"]
            .as_str()
            .is_some_and(|value| value.starts_with("ORD-agent2-rec-"))
    );

    let (status, actions) =
        json_request(&app, "GET", "/api/v1/me/next-actions", &patient_auth, None).await;
    assert_eq!(status, StatusCode::OK, "{actions}");
    let recommendation_titles: Vec<String> = actions["items"]
        .as_array()
        .expect("next action items")
        .iter()
        .filter(|item| item["kind"] == "recommendation")
        .filter_map(|item| item["title"].as_str().map(ToString::to_string))
        .collect();
    assert!(
        recommendation_titles
            .iter()
            .any(|title| title == "Book cardiology follow-up")
    );
    assert!(
        !recommendation_titles
            .iter()
            .any(|title| title == "Internal staff-only note")
    );

    let (status, decision) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/recommendations/{recommendation_id}/decision"),
        &patient_auth,
        Some(json!({ "decision": "already_done", "note": "Done outside GMED" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{decision}");
    assert_eq!(decision["patient_decision"], "already_done");
    // A decided recommendation is no next action (QA 2026-11-01, Z2).
    let (status, actions) =
        json_request(&app, "GET", "/api/v1/me/next-actions", &patient_auth, None).await;
    assert_eq!(status, StatusCode::OK, "{actions}");
    assert!(
        !actions["items"]
            .as_array()
            .expect("next action items")
            .iter()
            .any(|item| item["title"] == "Book cardiology follow-up"),
        "{actions}"
    );
    assert_eq!(decision["status"], "completed");

    let decision_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM patient_recommendation_decisions WHERE recommendation_id = $1",
    )
    .bind(Uuid::parse_str(recommendation_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(decision_count, 1);
}

#[tokio::test]
async fn next_actions_uses_invoice_visibility_contract() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("agent2-next");
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let order_id = seed_order(&pool, patient_id, admin_id, &tag).await;

    for (suffix, hide_amounts, pdf_visible) in [
        ("VISIBLE", false, true),
        ("HIDDEN", true, true),
        ("NOPDF", false, false),
    ] {
        sqlx::query(
            r#"INSERT INTO invoices (
                    order_id, patient_id, invoice_number, invoice_type, status,
                    due_date, total_net, total_vat, total_gross, paid_amount,
                    line_items, created_by, portal_visible, hide_amounts_from_patient,
                    pdf_visible_to_patient
               ) VALUES (
                    $1, $2, $3, 'final', 'sent',
                    current_date + 7, 100, 19, 119, 0,
                    '[]'::jsonb, $4, true, $5, $6
               )"#,
        )
        .bind(order_id)
        .bind(patient_id)
        .bind(format!("INV-{tag}-{suffix}"))
        .bind(admin_id)
        .bind(hide_amounts)
        .bind(pdf_visible)
        .execute(&pool)
        .await
        .unwrap();
    }

    let patient_auth = auth_header_for(patient_user_id, "patient");
    let (status, body) =
        json_request(&app, "GET", "/api/v1/me/next-actions", &patient_auth, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let titles: Vec<String> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter(|item| item["kind"] == "invoice_payment")
        .filter_map(|item| item["title"].as_str().map(ToString::to_string))
        .collect();

    assert!(titles.iter().any(|title| title.ends_with("VISIBLE")));
    assert!(titles.iter().any(|title| title.ends_with("NOPDF")));
    assert!(!titles.iter().any(|title| title.ends_with("HIDDEN")));

    let nopdf = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| {
            item["title"]
                .as_str()
                .is_some_and(|title| title.ends_with("NOPDF"))
        })
        .expect("nopdf invoice action");
    assert_eq!(nopdf["metadata"]["pdf_action_visible"], false);
}

#[tokio::test]
async fn next_actions_send_the_visit_time_as_a_berlin_instant() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("agent2-visit");
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let visit_date = gmed_server::app_time::today() + chrono::Duration::days(1);
    sqlx::query(
        r#"INSERT INTO appointments (
                patient_id, appointment_type, title, date, time_start, time_end,
                status, created_by
           ) VALUES ($1, 'medical', 'Clinic follow-up', $2, '09:00', '10:00', 'planned', $3)"#,
    )
    .bind(patient_id)
    .bind(visit_date)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let patient_auth = auth_header_for(patient_user_id, "patient");
    let (status, body) =
        json_request(&app, "GET", "/api/v1/me/next-actions", &patient_auth, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let visit = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["kind"] == "upcoming_appointment")
        .expect("upcoming appointment action");

    // 09:00 German time as an instant with an offset: a browser in another
    // time zone shows 09:00, not its own reading of a naive 09:00.
    let expected = gmed_server::app_time::from_local(visit_date.and_hms_opt(9, 0, 0).unwrap());
    let due_at = visit["due_at"].as_str().expect("appointment due_at");
    assert_eq!(
        chrono::DateTime::parse_from_rfc3339(due_at).expect("RFC 3339 due_at"),
        expected
    );
    // The wall-clock values stay as they are.
    assert_eq!(visit["metadata"]["date"], json!(visit_date.to_string()));
    assert_eq!(visit["metadata"]["time_start"], "09:00");
    assert_eq!(visit["metadata"]["time_end"], "10:00");
}

#[tokio::test]
async fn patient_translation_request_requires_own_visible_document() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("agent2-doc");
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let other_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-other")).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;

    let visible_doc = seed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("Visible {tag}"),
        "patient_visible",
    )
    .await;
    share_document_with_user(&pool, visible_doc, patient_user_id, admin_id).await;
    let internal_doc = seed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("Internal {tag}"),
        "internal",
    )
    .await;
    let other_doc = seed_document(
        &pool,
        other_patient_id,
        admin_id,
        &format!("Other {tag}"),
        "patient_visible",
    )
    .await;

    let patient_auth = auth_header_for(patient_user_id, "patient");
    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/documents/{visible_doc}/translation-requests"),
        &patient_auth,
        Some(json!({ "requested_language": "xx", "note": "Unknown language" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{created}");
    assert_eq!(created["message"], "Unknown translation target language");

    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/documents/{visible_doc}/translation-requests"),
        &patient_auth,
        Some(json!({ "requested_language": "de", "note": "Need German copy" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["requested_language"], "de");
    assert_eq!(created["request_source"], "patient_portal");

    for forbidden_doc in [internal_doc, other_doc] {
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/me/documents/{forbidden_doc}/translation-requests"),
            &patient_auth,
            Some(json!({ "requested_language": "de" })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    }

    let (status, list) = json_request(
        &app,
        "GET",
        "/api/v1/me/translation-requests",
        &patient_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list.as_array().expect("translation request list").len(), 1);

    let row = sqlx::query(
        "SELECT request_source FROM document_translation_requests WHERE document_id = $1",
    )
    .bind(visible_doc)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        row.try_get::<String, _>("request_source").unwrap(),
        "patient_portal"
    );
}

/// The patient sees only what was published: the processing note a manager
/// keeps on the document card and the name of whoever released the document
/// stay internal (QA C-12).
#[tokio::test]
async fn portal_document_leaves_out_processing_notes_and_releasing_staff() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("agent2-doc-notes");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;

    let internal_note = "Qa: Enforcement-Test (medizinisch abgewaehlt)";
    let document_id = seed_document(
        &pool,
        patient_id,
        pm_id,
        &format!("Kardiologie-Befund {tag}"),
        "released_internal",
    )
    .await;
    sqlx::query("UPDATE documents SET notes = $2 WHERE id = $1")
        .bind(document_id)
        .bind(internal_note)
        .execute(&pool)
        .await
        .unwrap();
    // Only a document with a stored file is released to the portal.
    store_synthetic_file(&pool, document_id).await;

    let pm_auth = auth_header_for(pm_id, "patient_manager");
    let (status, released) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/{document_id}/portal-release"),
        &pm_auth,
        Some(json!({ "channel": "patient_portal", "requires_confirmation": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released}");

    let patient_auth = auth_header_for(patient_user_id, "patient");
    let (status, list) =
        json_request(&app, "GET", "/api/v1/me/documents", &patient_auth, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let rows = list.as_array().expect("released documents");
    assert_eq!(rows.len(), 1, "{list}");
    assert_eq!(rows[0]["id"], json!(document_id));
    assert!(rows[0].get("notes").is_none(), "{list}");
    assert!(rows[0].get("shared_by_name").is_none(), "{list}");
    let payload = list.to_string();
    assert!(!payload.contains(internal_note), "{payload}");
    assert!(
        !payload.contains(&format!("patient_manager {tag}")),
        "{payload}"
    );

    // The manager keeps the note on the document card.
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}"),
        &pm_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["notes"], internal_note);
}

#[tokio::test]
async fn portal_recommendations_leave_out_staff_only_fields() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("agent2-rec-internal");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let pm_auth = auth_header_for(pm_id, "patient_manager");
    let patient_auth = auth_header_for(patient_user_id, "patient");

    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/recommendations"),
        &pm_auth,
        Some(json!({
            "title": "Kardiologische Kontrolle",
            "recommendation_type": "follow_up",
            "portal_visible": true,
            "lifecycle_status": "aktiv",
            "outcome_note": "Intern: Ergebnis offen",
            "outcome_at": "2026-12-31",
            "note_intern": "Intern: Patient erinnern"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["note_intern"], "Intern: Patient erinnern");
    let recommendation_id = created["id"].as_str().expect("recommendation id");

    let staff_only = [
        "note_intern",
        "lifecycle_status",
        "outcome_note",
        "outcome_at",
        "created_by",
        "created_by_name",
        "updated_by",
        "updated_by_name",
    ];
    let (status, list) = json_request(
        &app,
        "GET",
        "/api/v1/me/recommendations",
        &patient_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let rows = list.as_array().expect("recommendation list");
    assert_eq!(rows.len(), 1, "{list}");
    assert_eq!(rows[0]["title"], "Kardiologische Kontrolle");
    for key in staff_only {
        assert!(rows[0].get(key).is_none(), "{key} in {list}");
    }
    assert!(!list.to_string().contains("Intern:"), "{list}");

    let (status, decision) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/recommendations/{recommendation_id}/decision"),
        &patient_auth,
        Some(json!({ "decision": "need_consultation", "note": "Bitte anrufen" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{decision}");
    for key in staff_only {
        assert!(decision.get(key).is_none(), "{key} in {decision}");
    }

    // The manager keeps the internal fields.
    let (status, staff_list) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/recommendations"),
        &pm_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{staff_list}");
    let staff_row = staff_list
        .as_array()
        .expect("staff recommendation list")
        .iter()
        .find(|row| row["id"] == recommendation_id)
        .expect("staff sees the recommendation");
    assert_eq!(staff_row["note_intern"], "Intern: Patient erinnern");
    assert_eq!(staff_row["outcome_note"], "Intern: Ergebnis offen");

    // The patient's copy lists the published recommendation, no staff field
    // (QA 2026-11-01).
    let (status, export) =
        json_request(&app, "GET", "/api/v1/me/export", &patient_auth, None).await;
    assert_eq!(status, StatusCode::OK, "{export}");
    assert_eq!(
        export["recommendations"][0]["title"],
        "Kardiologische Kontrolle"
    );
    assert!(!export.to_string().contains("Intern:"), "{export}");

    // A period that ends before it starts is refused, also against a stored
    // end (QA 2026-11-01).
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/recommendations/{recommendation_id}/update"),
        &pm_auth,
        Some(json!({ "valid_to": "2026-01-01" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/recommendations/{recommendation_id}/update"),
        &pm_auth,
        Some(json!({ "valid_from": "2026-12-01" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"], "recommendation_period_inverted", "{body}");

    // Declining takes the open visit request along (QA 2026-11-01).
    let (status, requested) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/recommendations/{recommendation_id}/appointment-request"),
        &patient_auth,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{requested}");
    assert_eq!(requested["appointment_request_status"], "requested");
    let (status, declined) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/recommendations/{recommendation_id}/decision"),
        &patient_auth,
        Some(json!({ "decision": "declined" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{declined}");
    assert_eq!(declined["appointment_request_status"], "cancelled");

    // «Schon erledigt» does the same, so the leftover blocks no visit on
    // another recommendation (QA 2026-11-01, X2 bugs 2, 3).
    let mut portal_recommendations = Vec::new();
    for title in ["Sonografie", "Labor"] {
        let (status, created) = json_request(
            &app,
            "POST",
            &format!("/api/v1/patients/{patient_id}/recommendations"),
            &pm_auth,
            Some(json!({ "title": title, "portal_visible": true })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        portal_recommendations.push(created["id"].as_str().unwrap().to_string());
    }
    let request_visit = |recommendation: String| {
        let app = app.clone();
        let patient_auth = patient_auth.clone();
        async move {
            json_request(
                &app,
                "POST",
                &format!("/api/v1/me/recommendations/{recommendation}/appointment-request"),
                &patient_auth,
                Some(json!({})),
            )
            .await
        }
    };
    let (status, requested) = request_visit(portal_recommendations[0].clone()).await;
    assert_eq!(status, StatusCode::OK, "{requested}");
    // While it is open the refusal carries the code of the portal's own text.
    let (status, refused) = request_visit(portal_recommendations[1].clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "appointment_request_open_exists");
    let (status, done) = json_request(
        &app,
        "POST",
        &format!(
            "/api/v1/me/recommendations/{}/decision",
            portal_recommendations[0]
        ),
        &patient_auth,
        Some(json!({ "decision": "already_done" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["appointment_request_status"], "cancelled");
    let (status, requested) = request_visit(portal_recommendations[1].clone()).await;
    assert_eq!(status, StatusCode::OK, "{requested}");
    // The patient reads the reason in the portal (QA 2026-11-01, Y3 BUG-6).
    let reason: Option<String> =
        sqlx::query_scalar("SELECT reason FROM patient_appointment_requests WHERE id = $1::uuid")
            .bind(requested["appointment_request_id"].as_str().unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(reason.as_deref(), Some("Empfehlung: Labor"));

    // While it stands no second one; withdrawn, the visit can be asked for
    // again (QA 2026-11-01, Y3 BUG-7).
    let (status, refused) = request_visit(portal_recommendations[1].clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    sqlx::query("UPDATE patient_appointment_requests SET status = 'cancelled' WHERE id = $1::uuid")
        .bind(requested["appointment_request_id"].as_str().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let (status, again) = request_visit(portal_recommendations[1].clone()).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["appointment_request_status"], "requested", "{again}");
}

#[tokio::test]
async fn portal_translation_requests_leave_out_staff_working_data() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("agent2-translation-internal");
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let document_id = seed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("Visible {tag}"),
        "patient_visible",
    )
    .await;
    share_document_with_user(&pool, document_id, patient_user_id, admin_id).await;

    let patient_auth = auth_header_for(patient_user_id, "patient");
    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/documents/{document_id}/translation-requests"),
        &patient_auth,
        Some(json!({ "requested_language": "de", "note": "Need German copy" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let request_id = created["id"].as_str().expect("translation request id");

    let admin_auth = auth_header_for(admin_id, "ceo");
    let (status, updated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/update"),
        &admin_auth,
        Some(json!({
            "status": "in_progress",
            "note": "Intern: Glossar pruefen",
            "source_text": "OCR Rohtext",
            "translated_text": "Entwurf der Uebersetzung"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");

    let (status, list) = json_request(
        &app,
        "GET",
        "/api/v1/me/translation-requests",
        &patient_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let rows = list.as_array().expect("translation request list");
    assert_eq!(rows.len(), 1, "{list}");
    assert_eq!(rows[0]["status"], "in_progress");
    for key in [
        "note",
        "source_text",
        "translated_text",
        "translated_by",
        "translated_by_name",
    ] {
        assert!(rows[0].get(key).is_none(), "{key} in {list}");
    }
    let payload = list.to_string();
    assert!(!payload.contains("Intern:"), "{payload}");
    assert!(!payload.contains("Entwurf"), "{payload}");

    // Staff keep the working note.
    let (status, staff_list) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{document_id}/translation-requests"),
        &admin_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{staff_list}");
    let staff_row = staff_list
        .as_array()
        .expect("staff translation request list")
        .iter()
        .find(|row| row["id"] == request_id)
        .expect("staff sees the request");
    assert_eq!(staff_row["note"], "Intern: Glossar pruefen");
}

/// Owner request 2026-11-28: a translation the patient asks for in the portal
/// becomes a task of the patient's manager (the CEO without one), the staff
/// are notified, and the task ends with the request.
#[tokio::test]
async fn a_portal_translation_request_becomes_a_task_and_a_notification() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("translation-task");
    let pm_id = seed_user(&pool, &format!("{tag}-pm"), "patient_manager").await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    let document_id = seed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("Befund {tag}"),
        "patient_visible",
    )
    .await;
    share_document_with_user(&pool, document_id, patient_user_id, admin_id).await;

    let patient_auth = auth_header_for(patient_user_id, "patient");
    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/documents/{document_id}/translation-requests"),
        &patient_auth,
        Some(json!({ "requested_language": "ru" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let request_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();

    let (task_id, assigned_to, assigned_by, title, task_patient, task_status): (
        Uuid,
        Uuid,
        Uuid,
        String,
        Option<Uuid>,
        String,
    ) = sqlx::query_as(
        r#"SELECT id, assigned_to, assigned_by, title, patient_id, status
           FROM tasks WHERE source_translation_request_id = $1"#,
    )
    .bind(request_id)
    .fetch_one(&pool)
    .await
    .expect("the request has its task");
    assert_eq!(assigned_to, pm_id);
    assert_eq!(assigned_by, pm_id, "a patient never authors a task");
    assert_eq!(task_patient, Some(patient_id));
    assert_eq!(task_status, "open");
    assert!(title.starts_with("Übersetzung angefragt"), "{title}");
    assert!(title.ends_with("(RU)"), "{title}");

    let notified: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM user_notifications
           WHERE user_id = $1 AND kind = 'translation_request' AND entity_id = $2"#,
    )
    .bind(pm_id)
    .bind(request_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(notified, 1);

    // The manager's work center lists it.
    let pm_auth = auth_header_for(pm_id, "patient_manager");
    let (status, items) = json_request(
        &app,
        "GET",
        &format!("/api/v1/concierge-operational-items?assigned_to={pm_id}"),
        &pm_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{items}");
    assert!(
        items
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == task_id.to_string()),
        "{items}"
    );

    // Fulfilled: the task is done too.
    let admin_auth = auth_header_for(admin_id, "ceo");
    let (status, updated) = json_request(
        &app,
        "POST",
        &format!("/api/v1/documents/translation-requests/{request_id}/update"),
        &admin_auth,
        Some(json!({ "status": "completed", "translated_text": "Перевод" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let task_status: String = sqlx::query_scalar("SELECT status FROM tasks WHERE id = $1")
        .bind(task_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(task_status, "completed");

    // Without a manager the CEO gets the task and the notification.
    let lone_tag = unique_tag("translation-task-ceo");
    let lone_user_id = seed_user(&pool, &lone_tag, "patient").await;
    let lone_patient_id = seed_patient(&pool, admin_id, &lone_tag).await;
    seed_patient_assignment(&pool, lone_patient_id, lone_user_id, admin_id).await;
    let lone_document_id = seed_document(
        &pool,
        lone_patient_id,
        admin_id,
        &format!("Befund {lone_tag}"),
        "patient_visible",
    )
    .await;
    share_document_with_user(&pool, lone_document_id, lone_user_id, admin_id).await;
    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/documents/{lone_document_id}/translation-requests"),
        &auth_header_for(lone_user_id, "patient"),
        Some(json!({ "requested_language": "ru" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lone_request_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let (assignee_role, assignee_notified): (String, i64) = sqlx::query_as(
        r#"SELECT assignee.role::text,
                  (SELECT count(*) FROM user_notifications notice
                   WHERE notice.user_id = task.assigned_to
                     AND notice.kind = 'translation_request'
                     AND notice.entity_id = $1)
           FROM tasks task
           JOIN users assignee ON assignee.id = task.assigned_to
           WHERE task.source_translation_request_id = $1"#,
    )
    .bind(lone_request_id)
    .fetch_one(&pool)
    .await
    .expect("the request without a manager has its task");
    assert_eq!(assignee_role, "ceo");
    assert_eq!(assignee_notified, 1);
}

/// Owner request 2026-11-28: a doctor's dated instruction is tracked as a
/// task of the patient's manager and reminded on its due day.
#[tokio::test]
async fn dated_recommendation_is_tracked_by_a_task_and_reminded_on_its_due_day() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let app = ctx.app.clone();
    let pool = ctx.pool.clone();
    let admin_id = ctx.admin_id;
    let tag = unique_tag("rec-task");
    let pm_id = seed_user(&pool, &tag, "patient_manager").await;
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, pm_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, patient_user_id, admin_id).await;
    let pm_auth = auth_header_for(pm_id, "patient_manager");
    let patient_auth = auth_header_for(patient_user_id, "patient");

    let today = gmed_server::app_time::today();
    let due_today = today.format("%Y-%m-%d").to_string();
    let due_later = (today + chrono::Duration::days(40))
        .format("%Y-%m-%d")
        .to_string();

    let (status, created) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/recommendations"),
        &pm_auth,
        Some(json!({
            "title": "Remove the cast",
            "recommendation_type": "follow_up",
            "due_at": due_today,
            "portal_visible": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let recommendation_id =
        Uuid::parse_str(created["id"].as_str().expect("recommendation id")).unwrap();
    let update_path =
        format!("/api/v1/patients/{patient_id}/recommendations/{recommendation_id}/update");

    // One open task of the patient's manager, due on the due date.
    let first_task = sqlx::query(
        r#"SELECT id, status, assigned_to, assigned_by, title, patient_id, due_date,
                  task_scope, task_kind, task_audience
           FROM tasks WHERE source_recommendation_id = $1"#,
    )
    .bind(recommendation_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(first_task.len(), 1);
    let first_task_id: Uuid = first_task[0].get("id");
    assert_eq!(first_task[0].get::<String, _>("status"), "open");
    assert_eq!(first_task[0].get::<Uuid, _>("assigned_to"), pm_id);
    assert_eq!(first_task[0].get::<Uuid, _>("assigned_by"), pm_id);
    assert_eq!(first_task[0].get::<String, _>("title"), "Remove the cast");
    assert_eq!(
        first_task[0].get::<Option<Uuid>, _>("patient_id"),
        Some(patient_id)
    );
    assert_eq!(first_task[0].get::<String, _>("task_scope"), "general");
    assert_eq!(first_task[0].get::<String, _>("task_kind"), "task");
    assert_eq!(first_task[0].get::<String, _>("task_audience"), "internal");
    assert_eq!(
        gmed_server::app_time::date_of(
            first_task[0]
                .get::<Option<chrono::DateTime<chrono::Utc>>, _>("due_date")
                .expect("task due date")
        ),
        today
    );

    // The staff list across patients names the recommendation.
    let (status, listed) = json_request(
        &app,
        "GET",
        &format!("/api/v1/tasks?source=recommendation&patient_id={patient_id}"),
        &pm_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let listed = listed.as_array().expect("task list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], json!(first_task_id));
    assert_eq!(
        listed[0]["source_recommendation_id"],
        json!(recommendation_id)
    );
    let (status, refused) =
        json_request(&app, "GET", "/api/v1/tasks?source=else", &pm_auth, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // Saving the form again changes nothing; a new title reaches the task.
    let (status, saved) = json_request(
        &app,
        "POST",
        &update_path,
        &pm_auth,
        Some(json!({ "title": "Remove the cast (left arm)", "due_at": due_today })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let titles: Vec<String> =
        sqlx::query_scalar("SELECT title FROM tasks WHERE source_recommendation_id = $1")
            .bind(recommendation_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(titles, vec!["Remove the cast (left arm)".to_string()]);

    // The due day: one reminder per recipient, once.
    let reminded = |kind: &'static str, user_id: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                r#"SELECT COUNT(*) FROM user_notifications
                   WHERE entity_type = 'recommendation' AND entity_id = $1
                     AND kind = $2 AND user_id = $3"#,
            )
            .bind(recommendation_id)
            .bind(kind)
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    gmed_server::routes::patient_recommendations::run_recommendation_reminder_scheduler_once(
        &ctx.state,
    )
    .await;
    gmed_server::routes::patient_recommendations::run_recommendation_reminder_scheduler_once(
        &ctx.state,
    )
    .await;
    assert_eq!(
        reminded("recommendation_due_today", patient_user_id).await,
        1
    );
    assert!(reminded("recommendation_due_today", pm_id).await >= 1);
    assert_eq!(
        reminded("recommendation_due_soon", patient_user_id).await,
        0
    );

    // The due date is removed: the task is cancelled, not deleted.
    let (status, cleared) = json_request(
        &app,
        "POST",
        &update_path,
        &pm_auth,
        Some(json!({ "due_at": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert!(cleared["due_at"].is_null(), "{cleared}");
    let first_status: String = sqlx::query_scalar("SELECT status FROM tasks WHERE id = $1")
        .bind(first_task_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(first_status, "cancelled");

    // A new due date: a new task, and both due reminders are open again.
    let (status, moved) = json_request(
        &app,
        "POST",
        &update_path,
        &pm_auth,
        Some(json!({ "due_at": due_later })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    let live_tasks: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT id FROM tasks
           WHERE source_recommendation_id = $1 AND status = 'open'"#,
    )
    .bind(recommendation_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(live_tasks.len(), 1);
    let second_task_id = live_tasks[0];
    assert_ne!(second_task_id, first_task_id);
    let marks_open: bool = sqlx::query_scalar(
        r#"SELECT due_lead_reminder_sent_at IS NULL AND due_day_reminder_sent_at IS NULL
           FROM patient_recommendations WHERE id = $1"#,
    )
    .bind(recommendation_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(marks_open);

    // «Schon erledigt» by the patient completes the task.
    let (status, decision) = json_request(
        &app,
        "POST",
        &format!("/api/v1/me/recommendations/{recommendation_id}/decision"),
        &patient_auth,
        Some(json!({ "decision": "already_done" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{decision}");
    let second =
        sqlx::query("SELECT status, completed_at IS NOT NULL AS done FROM tasks WHERE id = $1")
            .bind(second_task_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(second.get::<String, _>("status"), "completed");
    assert!(second.get::<bool, _>("done"));

    // Deleting the recommendation keeps both tasks as history.
    let (status, deleted) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/recommendations/{recommendation_id}/delete"),
        &pm_auth,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{deleted}");
    let kept: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM tasks WHERE id = ANY($1) AND source_recommendation_id IS NULL",
    )
    .bind(vec![first_task_id, second_task_id])
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kept, 2);
}
