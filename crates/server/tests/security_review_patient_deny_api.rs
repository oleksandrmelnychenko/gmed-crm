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

fn bearer(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

async fn call(
    app: &axum::Router,
    method: &str,
    path: &str,
    auth: &str,
    body: Option<Value>,
) -> (StatusCode, String) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", auth)
        .header("Content-Type", "application/json")
        .body(match body {
            Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
            None => Body::empty(),
        })
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn tag() -> String {
    Uuid::new_v4().simple().to_string()[..10].to_string()
}

async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!(
        "deny-{tag}-{}@example.test",
        Uuid::new_v4().simple()
    ))
    .bind(format!("Deny {role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, admin: Uuid, tag: &str, suffix: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (
               patient_id, first_name, last_name, birth_date, gender, created_by,
               functional_labels
           ) VALUES ($1, 'Deny', $2, '1990-01-01', 'diverse', $3, ARRAY['high_risk'])
           RETURNING id"#,
    )
    .bind(format!("DN-{tag}-{suffix}"))
    .bind(format!("Lastname{suffix}{tag}"))
    .bind(admin)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn last_name(tag: &str, suffix: &str) -> String {
    format!("Lastname{suffix}{tag}")
}

async fn assign(pool: &PgPool, patient: Uuid, user: Uuid, admin: Uuid) {
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient)
    .bind(user)
    .bind(admin)
    .execute(pool)
    .await
    .unwrap();
}

async fn deny(pool: &PgPool, user: Uuid, role: &str, patient: Uuid, admin: Uuid) {
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
               user_id, granted_for_role, resource_type, scope_type,
               resource_id, capability, effect, granted_by
           ) VALUES ($1, $2, 'patient', 'record', $3, 'view', 'deny', $4)"#,
    )
    .bind(user)
    .bind(role)
    .bind(patient)
    .bind(admin)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_provider(pool: &PgPool, tag: &str, suffix: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, fachbereich, address_country)
           VALUES ($1, 'medical', 'Berlin', 'Clinic', 'Germany')
           RETURNING id"#,
    )
    .bind(format!("Deny clinic {tag} {suffix}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_order(pool: &PgPool, patient: Uuid, admin: Uuid, tag: &str, suffix: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("DN-{tag}-{suffix}"))
    .bind(patient)
    .bind(admin)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_external_invoice(
    pool: &PgPool,
    admin: Uuid,
    patient: Uuid,
    order: Option<Uuid>,
    provider: Uuid,
    number: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO external_invoices (
               order_id, patient_id, provider_id, external_invoice_number,
               invoice_date, due_date, amount_net, amount_vat, amount_gross,
               currency, status, paid_by, created_by
           ) VALUES (
               $1, $2, $3, $4, CURRENT_DATE, CURRENT_DATE,
               84.03, 15.97, 100, 'EUR', 'approved', 'unpaid', $5
           ) RETURNING id"#,
    )
    .bind(order)
    .bind(patient)
    .bind(provider)
    .bind(number)
    .bind(admin)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn dashboard_lists_and_counts_leave_a_denied_patient_out() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let a = seed_patient(&pool, admin, &tag, "A").await;
    let b = seed_patient(&pool, admin, &tag, "B").await;
    let provider = seed_provider(&pool, &tag, "visit").await;
    for patient in [a, b] {
        assign(&pool, patient, manager, admin).await;
        sqlx::query(
            r#"INSERT INTO appointments (
                   patient_id, provider_id, owner_user_id, appointment_type, title,
                   date, time_start, time_end, status, created_by
               ) VALUES ($1, $2, $3, 'medical', 'Deny visit', CURRENT_DATE + 1,
                         '09:00', '10:00', 'planned', $4)"#,
        )
        .bind(patient)
        .bind(provider)
        .bind(manager)
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
    }
    let token = bearer(manager, "patient_manager");

    let (status, body) = call(
        &app,
        "GET",
        "/api/v1/stats/appointments/upcoming",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&last_name(&tag, "B")), "{body}");

    deny(&pool, manager, "patient_manager", b, admin).await;

    let (status, body) = call(
        &app,
        "GET",
        "/api/v1/stats/appointments/upcoming",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&last_name(&tag, "A")), "{body}");
    assert!(!body.contains(&last_name(&tag, "B")), "{body}");

    let (status, body) = call(&app, "GET", "/api/v1/stats/risk-analysis", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&last_name(&tag, "A")), "{body}");
    assert!(!body.contains(&last_name(&tag, "B")), "{body}");

    let assistant = seed_user(&pool, &tag, "ceo_assistant").await;
    let other_assistant = seed_user(&pool, &tag, "ceo_assistant").await;
    deny(&pool, assistant, "ceo_assistant", b, admin).await;
    let total = |body: &str| -> i64 {
        serde_json::from_str::<Value>(body).unwrap()["total"]
            .as_i64()
            .unwrap()
    };
    let path = "/api/v1/stats/dashboard/demographics?period=all";
    let (status, with_deny) =
        call(&app, "GET", path, &bearer(assistant, "ceo_assistant"), None).await;
    assert_eq!(status, StatusCode::OK, "{with_deny}");
    let (status, without) = call(
        &app,
        "GET",
        path,
        &bearer(other_assistant, "ceo_assistant"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{without}");
    assert_eq!(total(&with_deny) + 1, total(&without));
}

#[tokio::test]
async fn finance_lists_drop_or_blank_a_denied_patient() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let billing = seed_user(&pool, &tag, "billing").await;
    let a = seed_patient(&pool, admin, &tag, "A").await;
    let b = seed_patient(&pool, admin, &tag, "B").await;
    let provider = seed_provider(&pool, &tag, "fin").await;
    let order_a = seed_order(&pool, a, admin, &tag, "A").await;
    let order_b = seed_order(&pool, b, admin, &tag, "B").await;
    let number_a = format!("EXT-A-{tag}");
    let number_b = format!("EXT-B-{tag}");
    seed_external_invoice(&pool, admin, a, Some(order_a), provider, &number_a).await;
    seed_external_invoice(&pool, admin, b, Some(order_b), provider, &number_b).await;
    let source_document = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
               id, patient_id, auto_name, original_filename, art, category,
               status, visibility, is_medical, mime_type, file_size,
               version_root_document_id, version_number, uploaded_by
           ) VALUES (
               $1, $2, 'Deny invoice scan', 'deny-invoice.pdf', 'invoice', 'invoice',
               'active', 'internal', false, 'application/pdf', 128, $1, 1, $3
           )"#,
    )
    .bind(source_document)
    .bind(b)
    .bind(admin)
    .execute(&pool)
    .await
    .unwrap();
    let unassigned_b: Uuid = sqlx::query_scalar(
        r#"INSERT INTO external_invoices (
               patient_id, provider_id, external_invoice_number, source_document_id,
               invoice_date, due_date, amount_net, amount_vat, amount_gross,
               currency, status, paid_by, created_by
           ) VALUES (
               $1, $2, $3, $4, CURRENT_DATE, CURRENT_DATE,
               84.03, 15.97, 100, 'EUR', 'approved', 'unpaid', $5
           ) RETURNING id"#,
    )
    .bind(b)
    .bind(provider)
    .bind(format!("EXT-U-{tag}"))
    .bind(source_document)
    .bind(admin)
    .fetch_one(&pool)
    .await
    .unwrap();
    for order in [order_a, order_b] {
        sqlx::query(
            "INSERT INTO order_debt_management (order_id, status) VALUES ($1, 'review_required')",
        )
        .bind(order)
        .execute(&pool)
        .await
        .unwrap();
    }
    for (patient, order) in [(a, order_a), (b, order_b)] {
        sqlx::query(
            r#"INSERT INTO accounting_entries (
                   entry_kind, direction, category, order_id, patient_id, entry_date,
                   description, amount_net, amount_gross, currency, created_by
               ) VALUES ('invoice_payment', 'income', 'service_revenue', $1, $2,
                         CURRENT_DATE, 'Deny ledger entry', 100, 100, 'EUR', $3)"#,
        )
        .bind(order)
        .bind(patient)
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
    }
    deny(&pool, billing, "billing", b, admin).await;
    let token = bearer(billing, "billing");
    let a_name = last_name(&tag, "A");
    let b_name = last_name(&tag, "B");

    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/external-invoices?search={tag}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&number_a), "{body}");
    assert!(!body.contains(&number_b), "{body}");
    assert!(!body.contains(&b_name), "{body}");
    let payload: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(payload["total"], json!(1), "{body}");

    let (status, body) = call(
        &app,
        "GET",
        "/api/v1/orders/debt-management?open_only=false",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&format!("DN-{tag}-A")), "{body}");
    assert!(!body.contains(&format!("DN-{tag}-B")), "{body}");

    let (status, body) = call(
        &app,
        "GET",
        "/api/v1/company-financial-position?currency=EUR",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&number_b), "{body}");
    assert!(body.contains(&a_name), "{body}");
    assert!(!body.contains(&b_name), "{body}");
    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/company-financial-position?currency=EUR&search={b_name}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!body.contains(&b_name), "{body}");

    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/company-provider-statements/{provider}?currency=EUR"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&number_b), "{body}");
    assert!(!body.contains(&b_name), "{body}");

    let year = chrono::Utc::now().format("%Y").to_string();
    for path in [
        format!("/api/v1/invoices/accounting-ledger?year={year}&currency=EUR"),
        format!("/api/v1/invoices/accounting-ledger/export?year={year}&currency=EUR"),
    ] {
        let (status, body) = call(&app, "GET", &path, &token, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert!(body.contains(&a_name), "{path}: {body}");
        assert!(!body.contains(&b_name), "{path}: {body}");
    }

    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/v1/external-invoices/{unassigned_b}/update"),
        &token,
        Some(json!({ "supplier_name": "Changed" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn basket_queue_leaves_a_denied_patient_out() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let billing = seed_user(&pool, &tag, "billing").await;
    let a = seed_patient(&pool, admin, &tag, "A").await;
    let b = seed_patient(&pool, admin, &tag, "B").await;
    for (patient, suffix) in [(a, "A"), (b, "B")] {
        let order = seed_order(&pool, patient, admin, &tag, suffix).await;
        let line: Uuid = sqlx::query_scalar(
            r#"INSERT INTO order_leistungen (
                   order_id, patient_id, description, quantity, unit_price, currency, vat_rate
               ) VALUES ($1, $2, 'Deny basket line', 1, 100, 'EUR', 19)
               RETURNING id"#,
        )
        .bind(order)
        .bind(patient)
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE order_leistungen SET status = 'delivered', delivered_at = now() WHERE id = $1",
        )
        .bind(line)
        .execute(&pool)
        .await
        .unwrap();
    }
    deny(&pool, billing, "billing", b, admin).await;
    let (status, body) = call(
        &app,
        "GET",
        "/api/v1/basket-billing-queue",
        &bearer(billing, "billing"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&format!("DN-{tag}-A")), "{body}");
    assert!(!body.contains(&format!("DN-{tag}-B")), "{body}");
}

#[tokio::test]
async fn compliance_export_consents_and_lookup_honour_a_deny() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let assistant = seed_user(&pool, &tag, "ceo_assistant").await;
    let a = seed_patient(&pool, admin, &tag, "A").await;
    let b = seed_patient(&pool, admin, &tag, "B").await;
    deny(&pool, assistant, "ceo_assistant", b, admin).await;
    let token = bearer(assistant, "ceo_assistant");

    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/admin/compliance/patient-lookup?search={tag}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&last_name(&tag, "A")), "{body}");
    assert!(!body.contains(&last_name(&tag, "B")), "{body}");

    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/admin/compliance/patient/{a}/consents"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/admin/compliance/patient/{b}/consents"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let manager = seed_user(&pool, &tag, "patient_manager").await;
    assign(&pool, b, manager, admin).await;
    deny(&pool, manager, "patient_manager", b, admin).await;
    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/admin/compliance/patient/{b}/export"),
        &bearer(manager, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn guardian_access_is_revoked_for_one_child_only() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let parent = seed_user(&pool, &tag, "patient").await;
    let first = seed_patient(&pool, admin, &tag, "C1").await;
    let second = seed_patient(&pool, admin, &tag, "C2").await;
    for child in [first, second] {
        sqlx::query(
            r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by, source)
               VALUES ($1, $2, $3, 'lead_guardian')"#,
        )
        .bind(child)
        .bind(parent)
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
    }

    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/v1/patients/{first}/revoke"),
        &bearer(admin, "ceo"),
        Some(json!({ "user_id": parent })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let active = |child: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS(SELECT 1 FROM patient_assignments
                   WHERE patient_id = $1 AND user_id = $2 AND revoked_at IS NULL)"#,
            )
            .bind(child)
            .bind(parent)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert!(!active(first).await);
    assert!(active(second).await);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'revoke_guardian_child_access' AND entity_id = $1",
    )
    .bind(first)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    let billing = seed_user(&pool, &tag, "billing").await;
    let (status, _) = call(
        &app,
        "POST",
        &format!("/api/v1/patients/{second}/revoke"),
        &bearer(billing, "billing"),
        Some(json!({ "user_id": parent })),
    )
    .await;
    assert_ne!(status, StatusCode::OK);
    assert!(active(second).await);
}

#[tokio::test]
async fn task_shortcuts_yield_to_a_patient_deny() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let a = seed_patient(&pool, admin, &tag, "A").await;
    let b = seed_patient(&pool, admin, &tag, "B").await;
    let mut tasks = Vec::new();
    for (patient, suffix) in [(a, "A"), (b, "B")] {
        assign(&pool, patient, manager, admin).await;
        let task: Uuid = sqlx::query_scalar(
            r#"INSERT INTO tasks (title, assigned_to, assigned_by, patient_id)
               VALUES ($1, $2, $3, $4) RETURNING id"#,
        )
        .bind(format!("Deny task {suffix} {tag}"))
        .bind(manager)
        .bind(admin)
        .bind(patient)
        .fetch_one(&pool)
        .await
        .unwrap();
        tasks.push(task);
    }
    deny(&pool, manager, "patient_manager", b, admin).await;
    let token = bearer(manager, "patient_manager");

    let (status, body) = call(&app, "GET", "/api/v1/tasks", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&format!("Deny task A {tag}")), "{body}");
    assert!(!body.contains(&format!("Deny task B {tag}")), "{body}");

    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/tasks/{}", tasks[1]),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn documents_of_a_denied_patient_are_closed() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let assistant = seed_user(&pool, &tag, "ceo_assistant").await;
    let a = seed_patient(&pool, admin, &tag, "A").await;
    let b = seed_patient(&pool, admin, &tag, "B").await;
    let mut documents = Vec::new();
    for (patient, suffix) in [(a, "A"), (b, "B")] {
        assign(&pool, patient, manager, admin).await;
        let id = Uuid::new_v4();
        sqlx::query(
            r#"INSERT INTO documents (
                   id, patient_id, auto_name, original_filename, art, category,
                   status, visibility, is_medical, mime_type, file_size,
                   version_root_document_id, version_number, uploaded_by
               ) VALUES (
                   $1, $2, $3, $4, 'other', 'general',
                   'active', 'released_internal', false, 'application/pdf', 128,
                   $1, 1, $5
               )"#,
        )
        .bind(id)
        .bind(patient)
        .bind(format!("Deny document {suffix} {tag}"))
        .bind(format!("deny-{suffix}-{tag}.pdf"))
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
        documents.push(id);
    }
    deny(&pool, manager, "patient_manager", b, admin).await;
    deny(&pool, assistant, "ceo_assistant", b, admin).await;

    for (user, role) in [(manager, "patient_manager"), (assistant, "ceo_assistant")] {
        let token = bearer(user, role);
        let (status, body) = call(
            &app,
            "GET",
            &format!("/api/v1/documents/{}", documents[0]),
            &token,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{role}: {body}");
        let (status, body) = call(
            &app,
            "GET",
            &format!("/api/v1/documents/{}", documents[1]),
            &token,
            None,
        )
        .await;
        assert!(
            matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
            "{role}: {status} {body}"
        );
        let (status, body) = call(
            &app,
            "GET",
            &format!("/api/v1/documents?patient_id={b}"),
            &token,
            None,
        )
        .await;
        assert!(
            !body.contains(&format!("deny-B-{tag}")),
            "{role}: {status} {body}"
        );
    }
}

#[tokio::test]
async fn service_group_writes_honour_a_deny_and_the_lead_order_owner() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let other = seed_user(&pool, &tag, "patient_manager").await;
    let open = seed_patient(&pool, admin, &tag, "A").await;
    let denied = seed_patient(&pool, admin, &tag, "B").await;
    assign(&pool, open, manager, admin).await;
    assign(&pool, denied, manager, admin).await;
    deny(&pool, manager, "patient_manager", denied, admin).await;
    let open_order = seed_order(&pool, open, admin, &tag, "A").await;
    let denied_order = seed_order(&pool, denied, admin, &tag, "B").await;
    let token = bearer(manager, "patient_manager");
    let body = || Some(json!({ "group_title": format!("Deny group {tag}") }));

    let (status, text) = call(
        &app,
        "POST",
        &format!("/api/v1/orders/{denied_order}/service-groups"),
        &token,
        body(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{text}");
    let (status, text) = call(
        &app,
        "POST",
        &format!("/api/v1/orders/{open_order}/service-groups"),
        &token,
        body(),
    )
    .await;
    assert_ne!(status, StatusCode::FORBIDDEN, "{text}");

    let lead: Uuid = sqlx::query_scalar(
        "INSERT INTO leads (first_name, last_name, date_of_birth, created_by)
         VALUES ('Deny', $1, '1990-01-01', $2) RETURNING id",
    )
    .bind(format!("Lead{tag}"))
    .bind(manager)
    .fetch_one(&pool)
    .await
    .unwrap();
    let lead_order: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, source_lead_id, phase, status, currency, created_by)
           VALUES ($1, $2, 'execution', 'active', 'EUR', $3)
           RETURNING id"#,
    )
    .bind(format!("DN-{tag}-L"))
    .bind(lead)
    .bind(manager)
    .fetch_one(&pool)
    .await
    .unwrap();
    let path = format!("/api/v1/orders/{lead_order}/service-groups");
    let (status, text) = call(
        &app,
        "POST",
        &path,
        &bearer(other, "patient_manager"),
        body(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{text}");
    let (status, text) = call(&app, "POST", &path, &token, body()).await;
    assert_ne!(status, StatusCode::FORBIDDEN, "{text}");
}

#[tokio::test]
async fn package_assignment_honours_a_deny_and_a_closed_order() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let open = seed_patient(&pool, admin, &tag, "A").await;
    let denied = seed_patient(&pool, admin, &tag, "B").await;
    assign(&pool, open, manager, admin).await;
    assign(&pool, denied, manager, admin).await;
    deny(&pool, manager, "patient_manager", denied, admin).await;
    let active_order = seed_order(&pool, open, admin, &tag, "A").await;
    let closed_order = seed_order(&pool, open, admin, &tag, "C").await;
    sqlx::query("UPDATE orders SET status = 'cancelled', cancelled_at = now() WHERE id = $1")
        .bind(closed_order)
        .execute(&pool)
        .await
        .unwrap();
    let token = bearer(manager, "patient_manager");
    let package = Uuid::new_v4();

    let (status, text) = call(
        &app,
        "POST",
        &format!("/api/v1/patients/{denied}/service-packages"),
        &token,
        Some(json!({ "package_id": package })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{text}");

    let path = format!("/api/v1/patients/{open}/service-packages");
    let (status, text) = call(
        &app,
        "POST",
        &path,
        &token,
        Some(json!({ "package_id": package, "order_id": closed_order })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{text}");

    let (status, text) = call(
        &app,
        "POST",
        &path,
        &token,
        Some(json!({ "package_id": package, "order_id": active_order })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{text}");
}

async fn seed_appointment(
    pool: &PgPool,
    patient: Uuid,
    provider: Uuid,
    appointment_type: &str,
    title: &str,
    notes: &str,
    days_ago: i32,
) {
    sqlx::query(
        r#"INSERT INTO appointments (
               patient_id, provider_id, appointment_type, title, location, notes,
               date, status, created_by
           ) VALUES ($1, $2, $3, $4, 'Hidden room', $5, CURRENT_DATE - $6, 'planned',
                     (SELECT created_by FROM patients WHERE id = $1))"#,
    )
    .bind(patient)
    .bind(provider)
    .bind(appointment_type)
    .bind(title)
    .bind(notes)
    .bind(days_ago)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn provider_interactions_follow_the_visit_scope_of_the_caller() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let concierge = seed_user(&pool, &tag, "concierge").await;
    let task_only = seed_patient(&pool, admin, &tag, "T").await;
    let assigned = seed_patient(&pool, admin, &tag, "S").await;
    assign(&pool, assigned, concierge, admin).await;
    sqlx::query(
        r#"INSERT INTO tasks (title, assigned_to, assigned_by, patient_id)
           VALUES ('Deny concierge task', $1, $2, $3)"#,
    )
    .bind(concierge)
    .bind(admin)
    .bind(task_only)
    .execute(&pool)
    .await
    .unwrap();
    let provider: Uuid = sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, fachbereich, address_country)
           VALUES ($1, 'non_medical', 'Berlin', 'Transfer', 'Germany')
           RETURNING id"#,
    )
    .bind(format!("Deny transfer {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let task_note = format!("TaskOnlyNote{tag}");
    let open_title = format!("AssignedVisit{tag}");
    let medical_note = format!("MedicalNote{tag}");
    let medical_title = format!("MedicalTitle{tag}");
    seed_appointment(
        &pool,
        task_only,
        provider,
        "non_medical",
        "Task visit",
        &task_note,
        1,
    )
    .await;
    seed_appointment(
        &pool,
        assigned,
        provider,
        "non_medical",
        &open_title,
        "open note",
        2,
    )
    .await;
    seed_appointment(
        &pool,
        assigned,
        provider,
        "medical",
        &medical_title,
        &medical_note,
        3,
    )
    .await;

    let token = bearer(concierge, "concierge");
    let (status, text) = call(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let body: Value = serde_json::from_str(&text).unwrap();
    let interactions = body["interactions"].as_array().unwrap();
    assert_eq!(interactions.len(), 1, "{text}");
    assert_eq!(interactions[0]["title"], open_title);
    let count_of = |patient: Uuid| {
        body["linked_patients"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == patient.to_string())
            .map(|row| row["appointment_count"].as_i64().unwrap_or_default())
            .unwrap_or_default()
    };
    assert_eq!(count_of(assigned), 1, "{text}");
    assert_eq!(count_of(task_only), 0, "{text}");
    for hidden in [&task_note, &medical_note, &medical_title] {
        assert!(!text.contains(hidden.as_str()), "{hidden} leaked: {text}");
    }

    let (status, text) = call(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider}"),
        &bearer(admin, "ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["interactions"].as_array().unwrap().len(), 3, "{text}");
}

async fn seed_hotel_task(
    pool: &PgPool,
    admin: Uuid,
    patient: Uuid,
    tag: &str,
    suffix: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO tasks (
               title, assigned_to, assigned_by, patient_id, task_kind, task_scope,
               service_kind, vendor_name, starts_at, ends_at, currency
           ) VALUES ($1, $2, $2, $3, 'event', 'concierge_operational',
                     'hotel', $4, now(), now() + INTERVAL '2 days', 'EUR')
           RETURNING id"#,
    )
    .bind(format!("Deny hotel {tag} {suffix}"))
    .bind(admin)
    .bind(patient)
    .bind(format!("Hotel {suffix}{tag}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn hotel_report_honours_patient_denies_for_listing_and_details() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let concierge = seed_user(&pool, &tag, "concierge").await;
    let open = seed_patient(&pool, admin, &tag, "A").await;
    let denied = seed_patient(&pool, admin, &tag, "B").await;
    let edit_denied = seed_patient(&pool, admin, &tag, "C").await;
    let open_task = seed_hotel_task(&pool, admin, open, &tag, "A").await;
    let denied_task = seed_hotel_task(&pool, admin, denied, &tag, "B").await;
    let edit_denied_task = seed_hotel_task(&pool, admin, edit_denied, &tag, "C").await;
    deny(&pool, concierge, "concierge", denied, admin).await;
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
               user_id, granted_for_role, resource_type, scope_type,
               resource_id, capability, effect, granted_by
           ) VALUES ($1, 'concierge', 'patient', 'record', $2, 'edit', 'deny', $3)"#,
    )
    .bind(concierge)
    .bind(edit_denied)
    .bind(admin)
    .execute(&pool)
    .await
    .unwrap();

    let token = bearer(concierge, "concierge");
    let today = chrono::Utc::now().date_naive();
    let period = format!(
        "from={}&to={}",
        today - chrono::Duration::days(2),
        today + chrono::Duration::days(2)
    );
    let (status, text) = call(
        &app,
        "GET",
        &format!("/api/v1/stats/reports/hotels?{period}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains(&last_name(&tag, "A")), "{text}");
    assert!(text.contains(&last_name(&tag, "C")), "{text}");
    assert!(!text.contains(&last_name(&tag, "B")), "{text}");
    assert!(!text.contains(&denied_task.to_string()), "{text}");

    let breakfast = json!({
        "breakfast_mode": "included",
        "breakfast_count": 2,
        "breakfast_payer": "unknown"
    });
    for task in [denied_task, edit_denied_task] {
        let (status, text) = call(
            &app,
            "PUT",
            &format!("/api/v1/stats/reports/hotels/task/{task}/rooms"),
            &token,
            Some(json!({ "room_count": 2 })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{text}");
        let (status, text) = call(
            &app,
            "PUT",
            &format!("/api/v1/stats/reports/hotels/task/{task}/breakfast"),
            &token,
            Some(breakfast.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{text}");
        let details: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM hotel_stay_statistics_details WHERE task_id = $1",
        )
        .bind(task)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(details, 0, "no details written for {task}");
    }

    let (status, text) = call(
        &app,
        "PUT",
        &format!("/api/v1/stats/reports/hotels/task/{open_task}/rooms"),
        &token,
        Some(json!({ "room_count": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let (status, text) = call(
        &app,
        "PUT",
        &format!("/api/v1/stats/reports/hotels/task/{open_task}/breakfast"),
        &token,
        Some(breakfast),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
}

async fn seed_patient_document(pool: &PgPool, patient: Uuid, admin: Uuid, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
               id, patient_id, auto_name, original_filename, art, category,
               status, visibility, is_medical, mime_type, file_size,
               version_root_document_id, version_number, uploaded_by
           ) VALUES (
               $1, $2, $3, $4, 'other', 'general',
               'active', 'released_internal', false, 'application/pdf', 128,
               $1, 1, $5
           )"#,
    )
    .bind(id)
    .bind(patient)
    .bind(name)
    .bind(format!("{name}.pdf"))
    .bind(admin)
    .execute(pool)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn timeline_documents_follow_the_document_rules() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let assistant = seed_user(&pool, &tag, "ceo_assistant").await;
    let patient = seed_patient(&pool, admin, &tag, "A").await;
    assign(&pool, patient, manager, admin).await;
    let open_name = format!("Timeline open {tag}");
    let closed_name = format!("Timeline closed {tag}");
    seed_patient_document(&pool, patient, admin, &open_name).await;
    let closed = seed_patient_document(&pool, patient, admin, &closed_name).await;
    for (user, role) in [(manager, "patient_manager"), (assistant, "ceo_assistant")] {
        sqlx::query(
            r#"INSERT INTO staff_user_access_rules (
                   user_id, granted_for_role, resource_type, scope_type,
                   resource_id, capability, effect, granted_by
               ) VALUES ($1, $2, 'document', 'record', $3, 'view', 'deny', $4)"#,
        )
        .bind(user)
        .bind(role)
        .bind(closed)
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
    }

    let path = format!("/api/v1/patients/{patient}/timeline?limit=200");
    for (user, role) in [(manager, "patient_manager"), (assistant, "ceo_assistant")] {
        let (status, body) = call(&app, "GET", &path, &bearer(user, role), None).await;
        assert_eq!(status, StatusCode::OK, "{role}: {body}");
        assert!(body.contains(&open_name), "{role}: {body}");
        assert!(!body.contains(&closed_name), "{role}: {body}");
    }
    let (status, body) = call(&app, "GET", &path, &bearer(admin, "ceo"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&open_name), "{body}");
    assert!(body.contains(&closed_name), "{body}");
}

#[tokio::test]
async fn clinical_record_and_pdfs_follow_the_field_policy() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let patient = seed_patient(&pool, admin, &tag, "A").await;
    assign(&pool, patient, manager, admin).await;
    let diagnosis = format!("Policy diagnosis {tag}");
    let allergy = format!("Policy allergy {tag}");
    let medication = format!("Policy medication {tag}");
    sqlx::query("INSERT INTO patient_diagnoses (patient_id, label) VALUES ($1, $2)")
        .bind(patient)
        .bind(&diagnosis)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO patient_clinical_warnings (patient_id, kind, label) VALUES ($1, 'allergie', $2)",
    )
    .bind(patient)
    .bind(&allergy)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO patient_medications (
               patient_id, handelsname, wirkstoff, hinweis, medication_series_id
           ) VALUES ($1, $2, 'Ibuprofen', 'nach dem Essen', gen_random_uuid())"#,
    )
    .bind(patient)
    .bind(&medication)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"UPDATE field_access_policies SET access_level = 'hidden', condition_type = NULL
           WHERE role = 'patient_manager' AND entity_type = 'patient'
             AND field_name IN ('diagnosis', 'medications')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let manager_token = bearer(manager, "patient_manager");

    let clinical = format!("/api/v1/patients/{patient}/clinical");
    let (status, body) = call(&app, "GET", &clinical, &manager_token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!body.contains(&diagnosis), "{body}");
    assert!(!body.contains(&medication), "{body}");
    assert!(body.contains(&allergy), "{body}");
    let value: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["diagnoses"], json!([]), "{body}");
    assert_eq!(value["medications"], json!([]), "{body}");
    let (status, body) = call(&app, "GET", &clinical, &bearer(admin, "ceo"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&diagnosis), "{body}");
    assert!(body.contains(&allergy), "{body}");

    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient}/clinical.pdf?sections=diagnoses,medications"),
        &manager_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient}/medikationsplan.pdf"),
        &manager_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _) = call(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient}/clinical.pdf?sections=warnings"),
        &manager_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    sqlx::query(
        r#"UPDATE field_access_policies SET access_level = 'hidden', condition_type = NULL
           WHERE role = 'patient_manager' AND entity_type = 'patient'
             AND field_name = 'vitals'"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient}/lab-results.pdf"),
        &manager_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn external_invoice_writes_honour_a_patient_deny() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let billing = seed_user(&pool, &tag, "billing").await;
    let a = seed_patient(&pool, admin, &tag, "A").await;
    let b = seed_patient(&pool, admin, &tag, "B").await;
    let provider = seed_provider(&pool, &tag, "ext").await;
    let order_a = seed_order(&pool, a, admin, &tag, "A").await;
    let order_b = seed_order(&pool, b, admin, &tag, "B").await;
    let invoice_a = seed_external_invoice(
        &pool,
        admin,
        a,
        Some(order_a),
        provider,
        &format!("EA-{tag}"),
    )
    .await;
    let invoice_b = seed_external_invoice(
        &pool,
        admin,
        b,
        Some(order_b),
        provider,
        &format!("EB-{tag}"),
    )
    .await;
    let paid_b = seed_external_invoice(
        &pool,
        admin,
        b,
        Some(order_b),
        provider,
        &format!("EP-{tag}"),
    )
    .await;
    sqlx::query("UPDATE external_invoices SET status = 'received' WHERE id = ANY($1)")
        .bind(vec![invoice_a, invoice_b])
        .execute(&pool)
        .await
        .unwrap();
    deny(&pool, billing, "billing", b, admin).await;
    let billing_token = bearer(billing, "billing");
    let today = chrono::Utc::now()
        .with_timezone(&chrono_tz::Europe::Berlin)
        .format("%Y-%m-%d")
        .to_string();

    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/v1/external-invoices/{invoice_b}/approve"),
        &billing_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/v1/external-invoices/{paid_b}/patient-payment"),
        &billing_token,
        Some(json!({ "request_id": Uuid::new_v4(), "paid": true, "paid_on": today })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let unchanged: String =
        sqlx::query_scalar("SELECT status FROM external_invoices WHERE id = $1")
            .bind(invoice_b)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(unchanged, "received");

    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/v1/external-invoices/{invoice_a}/approve"),
        &billing_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/v1/external-invoices/{invoice_b}/approve"),
        &bearer(admin, "ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/v1/external-invoices/{paid_b}/patient-payment"),
        &bearer(admin, "ceo"),
        Some(json!({ "request_id": Uuid::new_v4(), "paid": true, "paid_on": today })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn consent_overview_counts_leave_a_denied_patient_out() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let a = seed_patient(&pool, admin, &tag, "A").await;
    let b = seed_patient(&pool, admin, &tag, "B").await;
    for patient in [a, b] {
        assign(&pool, patient, manager, admin).await;
        sqlx::query(
            r#"INSERT INTO consent_records (
                   patient_id, user_id, consent_type, granted, granted_at, context
               ) VALUES ($1, $2, 'dsgvo_data_transfer', true, now(), '{}'::jsonb)"#,
        )
        .bind(patient)
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
    }
    deny(&pool, manager, "patient_manager", b, admin).await;

    let (status, body) = call(
        &app,
        "GET",
        "/api/v1/admin/compliance/consents",
        &bearer(manager, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let value: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["total"], 1, "{body}");
    assert_eq!(value["granted_active"], 1, "{body}");
    assert_eq!(value["by_type"][0]["total"], 1, "{body}");
    assert!(!body.contains(&b.to_string()), "{body}");
    assert!(body.contains(&a.to_string()), "{body}");

    let (status, body) = call(
        &app,
        "GET",
        "/api/v1/admin/compliance/consents",
        &bearer(admin, "ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let value: Value = serde_json::from_str(&body).unwrap();
    assert!(value["total"].as_i64().unwrap() >= 2, "{body}");
}

#[tokio::test]
async fn vitals_lab_results_and_export_follow_the_field_policy() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let patient = seed_patient(&pool, admin, &tag, "A").await;
    assign(&pool, patient, manager, admin).await;
    let token = bearer(manager, "patient_manager");
    let paths = [
        format!("/api/v1/patients/{patient}/vitals"),
        format!("/api/v1/patients/{patient}/lab-results"),
        format!("/api/v1/admin/compliance/patient/{patient}/export"),
    ];
    for path in &paths[..2] {
        let (status, body) = call(&app, "GET", path, &token, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }

    sqlx::query(
        r#"UPDATE field_access_policies SET access_level = 'hidden', condition_type = NULL
           WHERE role = 'patient_manager' AND entity_type = 'patient'
             AND field_name = 'vitals'"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    for path in &paths {
        let (status, body) = call(&app, "GET", path, &token, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
    }
    for path in &paths[..2] {
        let (status, body) = call(&app, "GET", path, &bearer(admin, "ceo"), None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }
}

#[tokio::test]
async fn documents_sort_by_document_date_and_mark_the_applied_import() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let patient = seed_patient(&pool, admin, &tag, "A").await;
    let mut ids = Vec::new();
    for (name, date) in [("newer", "2026-11-20"), ("older", "2026-01-05")] {
        let id = Uuid::new_v4();
        sqlx::query(
            r#"INSERT INTO documents (
                   id, patient_id, auto_name, original_filename, art, category,
                   status, visibility, is_medical, mime_type, file_size,
                   version_root_document_id, version_number, uploaded_by, document_date
               ) VALUES (
                   $1, $2, $3, $3, 'other', 'general',
                   'active', 'internal', false, 'application/pdf', 128,
                   $1, 1, $4, $5::date
               )"#,
        )
        .bind(id)
        .bind(patient)
        .bind(format!("sort-{name}-{tag}.pdf"))
        .bind(admin)
        .bind(date)
        .execute(&pool)
        .await
        .unwrap();
        ids.push(id);
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let (newer, older) = (ids[0], ids[1]);
    sqlx::query(
        r#"INSERT INTO clinical_document_imports (patient_id, document_id, requested_by, status)
           VALUES ($1, $2, $3, 'applied'), ($1, $2, $3, 'failed'), ($1, $4, $3, 'review_required')"#,
    )
    .bind(patient)
    .bind(older)
    .bind(admin)
    .bind(newer)
    .execute(&pool)
    .await
    .unwrap();
    let token = bearer(admin, "ceo");
    let order_of = |body: &str| -> Vec<String> {
        let value: Value = serde_json::from_str(body).unwrap();
        let items = value["items"].as_array().cloned().unwrap_or_default();
        items
            .iter()
            .filter_map(|item| item["id"].as_str().map(str::to_string))
            .filter(|id| *id == newer.to_string() || *id == older.to_string())
            .collect()
    };
    let base = format!("/api/v1/documents?paged=true&patient_id={patient}");
    let (status, body) = call(&app, "GET", &base, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(order_of(&body), vec![older.to_string(), newer.to_string()]);
    let value: Value = serde_json::from_str(&body).unwrap();
    let flag = |id: Uuid| {
        value["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id.to_string())
            .map(|item| item["clinical_import_applied"].clone())
    };
    assert_eq!(flag(older), Some(json!(true)), "{body}");
    assert_eq!(flag(newer), Some(json!(false)), "{body}");
    let state = |id: Uuid| {
        value["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id.to_string())
            .map(|item| item["clinical_import_state"].clone())
    };
    assert_eq!(state(older), Some(json!("applied")), "{body}");
    assert_eq!(state(newer), Some(json!("review_required")), "{body}");

    // The patient card reads its own list.
    let (status, card) = call(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient}/documents"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{card}");
    let card: Value = serde_json::from_str(&card).unwrap();
    for (id, expected) in [(older, "applied"), (newer, "review_required")] {
        let item = card
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id.to_string())
            .unwrap_or_else(|| panic!("{id} in {card}"));
        assert_eq!(item["clinical_import_state"], expected, "{card}");
    }

    let (status, body) = call(
        &app,
        "GET",
        &format!("{base}&sort=document_date"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(order_of(&body), vec![newer.to_string(), older.to_string()]);
}

/// Security assessment 2027-01-01, AUTHZ-01..03: an invoice without a patient
/// of its own may be addressed to one.
#[tokio::test]
async fn counterparty_invoices_to_a_denied_patient_are_closed() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let billing = seed_user(&pool, &tag, "billing").await;
    let a = seed_patient(&pool, admin, &tag, "A").await;
    let b = seed_patient(&pool, admin, &tag, "B").await;
    sqlx::query("UPDATE patients SET address_street = $2, address_zip = '10115', address_city = 'Berlin', address_country = 'Germany' WHERE id = $1")
        .bind(b)
        .bind(format!("Lane {tag}"))
        .execute(&pool)
        .await
        .unwrap();
    deny(&pool, billing, "billing", b, admin).await;
    let ceo = bearer(admin, "ceo");
    let token = bearer(billing, "billing");
    let invoice_to = |patient: Uuid| {
        json!({
            "payer_patient_id": patient,
            "currency": "EUR",
            "line_items": [{
                "description": "Synthetic service",
                "quantity": "1",
                "unit_price_net": "10.00",
                "vat_rate": "19",
                "vat_category": "standard"
            }]
        })
    };
    let create = async |auth: &str, body: Value| {
        let (status, body) = call(&app, "POST", "/api/v1/invoices", auth, Some(body)).await;
        let id = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|value| value["id"].as_str().map(str::to_string))
            .unwrap_or_default();
        (status, body, id)
    };

    let (status, body, _) = create(&token, invoice_to(b)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body, _) = create(
        &token,
        json!({
            "entity_type": "patient",
            "entity_id": b,
            "contact_name": "Synthetic",
            "line_items": invoice_to(b)["line_items"]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let linked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM invoices WHERE payer_patient_id = $1 OR recipient_entity_id = $1 OR patient_id = $1",
    )
    .bind(b)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(linked, 0);

    let (status, body, open) = create(&token, invoice_to(a)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body, closed) = create(&ceo, invoice_to(b)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    for suffix in [
        "",
        "/pdf",
        "/draft",
        "/payments",
        "/refunds",
        "/credit-notes",
        "/dunning",
    ] {
        let path = format!("/api/v1/invoices/{closed}{suffix}");
        let (status, body) = call(&app, "GET", &path, &token, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
    }
    for (method, suffix, body) in [
        ("PUT", "related-order", json!({ "related_order_id": null })),
        (
            "POST",
            "payer",
            json!({ "payer_contact_name": "Synthetic" }),
        ),
        ("POST", "internal-note", json!({ "internal_note": "x" })),
    ] {
        let path = format!("/api/v1/invoices/{closed}/{suffix}");
        let (status, body) = call(&app, method, &path, &token, Some(body)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
    }
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/v1/invoices/{open}/payer"),
        &token,
        Some(json!({ "payer_patient_id": b })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    for suffix in ["", "/pdf"] {
        let path = format!("/api/v1/invoices/{open}{suffix}");
        let (status, body) = call(&app, "GET", &path, &token, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        let path = format!("/api/v1/invoices/{closed}{suffix}");
        let (status, body) = call(&app, "GET", &path, &ceo, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }

    sqlx::query("UPDATE invoices SET status = 'sent', released_at = now(), invoice_number = 'DN-' || id::text WHERE id = ANY($1::uuid[])")
        .bind(vec![
            Uuid::parse_str(&open).unwrap(),
            Uuid::parse_str(&closed).unwrap(),
        ])
        .execute(&pool)
        .await
        .unwrap();
    for path in [
        "/api/v1/invoices".to_string(),
        format!("/api/v1/invoices/recipients/directory?search={tag}"),
        "/api/v1/company-financial-position?currency=EUR".to_string(),
    ] {
        let (status, body) = call(&app, "GET", &path, &token, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert!(body.contains(&last_name(&tag, "A")), "{path}: {body}");
        assert!(!body.contains(&last_name(&tag, "B")), "{path}: {body}");
        let (status, body) = call(&app, "GET", &path, &ceo, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        assert!(body.contains(&last_name(&tag, "B")), "{path}: {body}");
    }
}
