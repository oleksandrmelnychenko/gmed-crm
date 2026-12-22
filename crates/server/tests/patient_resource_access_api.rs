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

fn auth_header_for(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

async fn json_request(
    app: &axum::Router,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", bearer)
        .header("Content-Type", "application/json")
        .body(match body {
            Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
            None => Body::empty(),
        })
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let payload = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    (status, payload)
}

fn unique_tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

async fn seed_staff_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!("{tag}-{}@example.com", Uuid::new_v4().simple()))
    .bind(format!("{role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (
                patient_id, first_name, last_name, birth_date, gender,
                clinical_warnings, notes, created_by
           ) VALUES ($1, $2, $3, '1990-01-01', 'diverse', $4, $5, $6)
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("First {tag}"))
    .bind(format!("Last {tag}"))
    .bind(format!("Clinical {tag}"))
    .bind(format!("Private {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient_assignment(
    pool: &PgPool,
    patient_id: Uuid,
    user_id: Uuid,
    assigned_by: Uuid,
) {
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)"#,
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(assigned_by)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_direct_patient_rule(
    pool: &PgPool,
    user_id: Uuid,
    role: &str,
    granted_by: Uuid,
    patient_id: Uuid,
    capability: &str,
    effect: &str,
) {
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
                user_id, granted_for_role, resource_type, scope_type,
                resource_id, capability, effect, granted_by
           ) VALUES ($1, $2, 'patient', 'record', $3, $4, $5, $6)"#,
    )
    .bind(user_id)
    .bind(role)
    .bind(patient_id)
    .bind(capability)
    .bind(effect)
    .bind(granted_by)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_document(
    pool: &PgPool,
    patient_id: Uuid,
    uploaded_by: Uuid,
    tag: &str,
    is_medical: bool,
) -> Uuid {
    let document_id = Uuid::new_v4();
    sqlx::query_scalar(
        r#"INSERT INTO documents (
                id, patient_id, auto_name, original_filename, art, category,
                status, visibility, is_medical, mime_type, file_size,
                version_root_document_id, version_number, uploaded_by
           ) VALUES (
                $1, $2, $3, $4, 'other', 'general',
                'active', 'released_internal', $5, 'application/pdf', 128,
                $1, 1, $6
           )
           RETURNING id"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(format!("Document {tag}"))
    .bind(format!("{tag}.pdf"))
    .bind(is_medical)
    .bind(uploaded_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_direct_document_rule(
    pool: &PgPool,
    user_id: Uuid,
    role: &str,
    granted_by: Uuid,
    document_id: Uuid,
    effect: &str,
) {
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
                user_id, granted_for_role, resource_type, scope_type,
                resource_id, capability, effect, granted_by
           ) VALUES ($1, $2, 'document', 'record', $3, 'view', $4, $5)"#,
    )
    .bind(user_id)
    .bind(role)
    .bind(document_id)
    .bind(effect)
    .bind(granted_by)
    .execute(pool)
    .await
    .unwrap();
}

async fn assign_patient_profile(
    pool: &PgPool,
    user_id: Uuid,
    admin_id: Uuid,
    patient_id: Uuid,
    tag: &str,
) {
    let profile_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO staff_access_profiles (name, created_by)
           VALUES ($1, $2)
           RETURNING id"#,
    )
    .bind(format!("Patient ACL {tag}"))
    .bind(admin_id)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO staff_access_profile_roles (profile_id, role)
           VALUES ($1, 'concierge')"#,
    )
    .bind(profile_id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO staff_access_profile_rules (
                profile_id, resource_type, scope_type, resource_id,
                capability, effect, created_by
           ) VALUES ($1, 'patient', 'record', $2, 'view', 'allow', $3)"#,
    )
    .bind(profile_id)
    .bind(patient_id)
    .bind(admin_id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO staff_access_profile_assignments (
                user_id, profile_id, assigned_for_role, assigned_by
           ) VALUES ($1, $2, 'concierge', $3)"#,
    )
    .bind(user_id)
    .bind(profile_id)
    .bind(admin_id)
    .execute(pool)
    .await
    .unwrap();
}

fn response_contains_patient(body: &Value, patient_id: Uuid) -> bool {
    body.as_array()
        .is_some_and(|rows| rows.iter().any(|row| row["id"] == patient_id.to_string()))
}

fn response_contains_resource(body: &Value, resource_id: Uuid) -> bool {
    body.as_array()
        .is_some_and(|rows| rows.iter().any(|row| row["id"] == resource_id.to_string()))
}

#[tokio::test]
async fn concierge_reads_only_explicitly_selected_patient_with_field_policies_intact() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("patient-acl-view");
    let concierge_id = seed_staff_user(&pool, &tag, "concierge").await;
    let allowed_id = seed_patient(&pool, admin_id, &format!("{tag}-allowed")).await;
    let hidden_id = seed_patient(&pool, admin_id, &format!("{tag}-hidden")).await;
    seed_direct_patient_rule(
        &pool,
        concierge_id,
        "concierge",
        admin_id,
        allowed_id,
        "view",
        "allow",
    )
    .await;
    sqlx::query(
        r#"INSERT INTO patient_relations (
                patient_id, related_patient_id, related_name, relation_type
           ) VALUES ($1, $2, 'Stored relation', 'relative')"#,
    )
    .bind(allowed_id)
    .bind(hidden_id)
    .execute(&pool)
    .await
    .unwrap();
    let bearer = auth_header_for(concierge_id, "concierge");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients?search={tag}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(response_contains_patient(&body, allowed_id));
    assert!(!response_contains_patient(&body, hidden_id));

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{allowed_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], allowed_id.to_string());
    assert!(body.get("clinical_warnings").is_none());
    assert!(body.get("notes").is_none());

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{allowed_id}/relations"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body[0]["related_patient_id"], Value::Null);
    assert_eq!(body[0]["related_patient_pid"], Value::Null);
    assert_eq!(body[0]["related_display_name"], "Stored relation");

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{hidden_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn concierge_reads_every_patient_with_an_active_order_and_no_other() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("concierge-active-order");
    let concierge_id = seed_staff_user(&pool, &tag, "concierge").await;
    let mut patients = Vec::new();
    for status in ["active", "paused", "completed"] {
        let patient_id = seed_patient(&pool, admin_id, &format!("{tag}-{status}")).await;
        sqlx::query(
            r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
               VALUES ($1, $2, 'execution', $3, $4)"#,
        )
        .bind(format!("ORD-{tag}-{status}"))
        .bind(patient_id)
        .bind(status)
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap();
        patients.push((status, patient_id));
    }
    let without_order = seed_patient(&pool, admin_id, &format!("{tag}-none")).await;
    patients.push(("none", without_order));
    let bearer = auth_header_for(concierge_id, "concierge");

    let (status, list) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients?search={tag}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    for (order_status, patient_id) in patients {
        let open = order_status == "active";
        assert_eq!(
            response_contains_patient(&list, patient_id),
            open,
            "list, order {order_status}"
        );
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/patients/{patient_id}"),
            &bearer,
            None,
        )
        .await;
        if open {
            assert_eq!(status, StatusCode::OK, "{body}");
            assert!(body.get("clinical_warnings").is_none());
            assert!(body.get("notes").is_none());
        } else {
            assert_eq!(status, StatusCode::FORBIDDEN, "order {order_status}");
        }
    }
}

#[tokio::test]
async fn direct_view_deny_overrides_assignment_and_profile_allow() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("patient-acl-deny");
    let concierge_id = seed_staff_user(&pool, &tag, "concierge").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    assign_patient_profile(&pool, concierge_id, admin_id, patient_id, &tag).await;
    let bearer = auth_header_for(concierge_id, "concierge");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
    seed_direct_patient_rule(
        &pool,
        concierge_id,
        "concierge",
        admin_id,
        patient_id,
        "view",
        "deny",
    )
    .await;

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/relations"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients?search={tag}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!response_contains_patient(&body, patient_id));
}

#[tokio::test]
async fn view_does_not_grant_edit_but_view_and_edit_allow_existing_patient_update() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("patient-acl-edit");
    let manager_id = seed_staff_user(&pool, &tag, "patient_manager").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_direct_patient_rule(
        &pool,
        manager_id,
        "patient_manager",
        admin_id,
        patient_id,
        "view",
        "allow",
    )
    .await;
    let bearer = auth_header_for(manager_id, "patient_manager");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &bearer,
        Some(json!({ "first_name": "Blocked" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    seed_direct_patient_rule(
        &pool,
        manager_id,
        "patient_manager",
        admin_id,
        patient_id,
        "edit",
        "allow",
    )
    .await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &bearer,
        Some(json!({ "first_name": "Allowed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let first_name: String = sqlx::query_scalar("SELECT first_name FROM patients WHERE id = $1")
        .bind(patient_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(first_name, "Allowed");

    let related_id = seed_patient(&pool, admin_id, &format!("{tag}-related")).await;
    seed_direct_patient_rule(
        &pool,
        manager_id,
        "patient_manager",
        admin_id,
        related_id,
        "view",
        "allow",
    )
    .await;
    let relation = json!({
        "related_patient_id": related_id,
        "related_name": "Related patient",
        "relation_type": "relative"
    });
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/relations"),
        &bearer,
        Some(relation.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    seed_direct_patient_rule(
        &pool,
        manager_id,
        "patient_manager",
        admin_id,
        related_id,
        "use",
        "allow",
    )
    .await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/relations"),
        &bearer,
        Some(relation),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    sqlx::query(
        r#"UPDATE staff_user_access_rules
           SET revoked_at = now(), revoked_by = $1
           WHERE user_id = $2
             AND resource_type = 'patient'
             AND resource_id = $3
             AND capability = 'edit'
             AND revoked_at IS NULL"#,
    )
    .bind(admin_id)
    .bind(manager_id)
    .bind(patient_id)
    .execute(&pool)
    .await
    .unwrap();
    seed_direct_patient_rule(
        &pool,
        manager_id,
        "patient_manager",
        admin_id,
        patient_id,
        "edit",
        "deny",
    )
    .await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/patients/{patient_id}/update"),
        &bearer,
        Some(json!({ "first_name": "Denied again" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn nested_patient_documents_respect_document_deny_and_medical_boundary() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("patient-doc-acl");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let visible_document_id = seed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("{tag}-visible"),
        false,
    )
    .await;
    let medical_document_id =
        seed_document(&pool, patient_id, admin_id, &format!("{tag}-medical"), true).await;

    let concierge_id = seed_staff_user(&pool, &tag, "concierge").await;
    seed_direct_patient_rule(
        &pool,
        concierge_id,
        "concierge",
        admin_id,
        patient_id,
        "view",
        "allow",
    )
    .await;
    let concierge_bearer = auth_header_for(concierge_id, "concierge");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/documents"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!response_contains_resource(&body, visible_document_id));
    assert!(!response_contains_resource(&body, medical_document_id));

    seed_direct_document_rule(
        &pool,
        concierge_id,
        "concierge",
        admin_id,
        visible_document_id,
        "allow",
    )
    .await;
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/documents"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(response_contains_resource(&body, visible_document_id));

    sqlx::query(
        r#"UPDATE staff_user_access_rules
           SET revoked_at = now(), revoked_by = $1
           WHERE user_id = $2
             AND resource_type = 'document'
             AND resource_id = $3
             AND capability = 'view'
             AND revoked_at IS NULL"#,
    )
    .bind(admin_id)
    .bind(concierge_id)
    .bind(visible_document_id)
    .execute(&pool)
    .await
    .unwrap();
    seed_direct_document_rule(
        &pool,
        concierge_id,
        "concierge",
        admin_id,
        visible_document_id,
        "deny",
    )
    .await;
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/documents"),
        &concierge_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!response_contains_resource(&body, visible_document_id));

    let billing_id = seed_staff_user(&pool, &tag, "billing").await;
    let billing_bearer = auth_header_for(billing_id, "billing");
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/documents"),
        &billing_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(response_contains_resource(&body, visible_document_id));
    assert!(!response_contains_resource(&body, medical_document_id));
}

async fn seed_provider(pool: &PgPool, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (
                name, provider_type, address_street, address_city, fachbereich, address_country, phone, email
           )
           VALUES ($1, 'medical', 'Clinic Street 1', $2, $3, 'Germany', $4, $5)
           RETURNING id"#,
    )
    .bind(format!("Clinic {tag}"))
    .bind(format!("City {tag}"))
    .bind(format!("Fach {tag}"))
    .bind(format!("+49-221-{tag}"))
    .bind(format!("{tag}@clinic.example"))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_appointment(
    pool: &PgPool,
    patient_id: Uuid,
    provider_id: Uuid,
    created_by: Uuid,
    appointment_type: &str,
    title: &str,
    date: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO appointments (
                patient_id, provider_id, appointment_type, title, date, status, created_by
           ) VALUES ($1, $2, $3, $4, $5::date, 'planned', $6)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(appointment_type)
    .bind(title)
    .bind(date)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn find_resource(body: &Value, resource_id: Uuid) -> Value {
    body.as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row["id"] == resource_id.to_string())
                .cloned()
        })
        .unwrap_or_else(|| panic!("resource {resource_id} missing from {body}"))
}

#[tokio::test]
async fn concierge_reads_patient_appointments_orders_and_timeline_without_money_or_medicine() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("patient-concierge-appointments");
    let concierge_id = seed_staff_user(&pool, &tag, "concierge").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let unassigned_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-unassigned")).await;
    seed_patient_assignment(&pool, patient_id, concierge_id, admin_id).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let service_title = format!("Airport transfer {tag}");
    let medical_title = format!("Cardiology consult {tag}");
    let service_appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        admin_id,
        "non_medical",
        &service_title,
        "2026-04-14",
    )
    .await;
    let medical_appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        admin_id,
        "medical",
        &medical_title,
        "2026-04-15",
    )
    .await;
    let bearer = auth_header_for(concierge_id, "concierge");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/appointments"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let service = find_resource(&body, service_appointment_id);
    assert_eq!(service["title"], service_title);
    assert_eq!(service["apt_type"], "non_medical");
    assert_eq!(service["provider_name"], format!("Clinic {tag}"));
    assert_eq!(service["is_blocked"], false);
    assert_eq!(service["visibility_mode"], "full");
    // A medical visit stays a restricted record, with its logistics shown.
    let medical = find_resource(&body, medical_appointment_id);
    assert_eq!(medical["title"], medical_title);
    assert_eq!(medical["apt_type"], "medical");
    assert_eq!(medical["date"], "2026-04-15");
    assert_eq!(medical["care_path_kind"], "regular");
    assert_eq!(medical["provider_name"], format!("Clinic {tag}"));
    assert_eq!(medical["is_online"], false);
    assert_eq!(medical["location"], Value::Null);
    assert_eq!(medical["is_blocked"], true);
    assert_eq!(medical["visibility_mode"], "logistics");

    let manager_id = seed_staff_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/appointments"),
        &auth_header_for(manager_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let medical = find_resource(&body, medical_appointment_id);
    assert_eq!(medical["title"], medical_title);
    assert_eq!(medical["provider_name"], format!("Clinic {tag}"));
    assert_eq!(medical["is_blocked"], false);
    assert_eq!(medical["visibility_mode"], "full");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{unassigned_patient_id}/appointments"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // Owner decision 2026-12-20: he reads the patient's orders and timeline
    // like a manager, without money and without medical content.
    let (order_id, _invoice_id) =
        seed_order_with_invoice(&pool, patient_id, admin_id, &tag, &[]).await;
    let needs = format!("Needs oncology {tag}");
    sqlx::query("UPDATE orders SET needs_description = $2, total_estimated = 4321 WHERE id = $1")
        .bind(order_id)
        .bind(&needs)
        .execute(&pool)
        .await
        .unwrap();
    let medical_line = format!("MRT Abklaerung {tag}");
    sqlx::query(
        r#"INSERT INTO order_leistungen (order_id, description, quantity, unit_price, provider_id)
           VALUES ($1, $2, 1, 900, $3)"#,
    )
    .bind(order_id)
    .bind(&medical_line)
    .bind(provider_id)
    .execute(&pool)
    .await
    .unwrap();
    let case_reason = format!("Case reason {tag}");
    seed_case(&pool, patient_id, admin_id, &tag, &case_reason).await;
    let draft_number = format!("ORD-DRAFT-{tag}");
    sqlx::query(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, intake_state, created_by)
           VALUES ($1, $2, 'discovery', 'active', 'draft', $3)"#,
    )
    .bind(&draft_number)
    .bind(patient_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/orders"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let order = find_resource(&body, order_id);
    assert_eq!(order["read_scope"], "concierge_services");
    assert_eq!(order["phase"], "execution");
    assert_eq!(order["needs_description"], Value::Null);
    assert_eq!(order["total_estimated"], Value::Null);
    assert_eq!(order["total_actual"], Value::Null);
    assert!(!body.to_string().contains(&draft_number), "{body}");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline?limit=200"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let text = body.to_string();
    assert!(
        text.contains(&medical_title),
        "the visit itself is shown: {text}"
    );
    assert!(text.contains(&service_title), "{text}");
    for closed in [
        &needs,
        &medical_line,
        &case_reason,
        &format!("INV-{tag}"),
        &draft_number,
    ] {
        assert!(!text.contains(closed.as_str()), "{closed} leaked: {text}");
    }
    let types = timeline_entity_types(&body);
    for closed in [
        "invoice", "case", "task", "relation", "contract", "quote", "clinical",
    ] {
        assert!(
            !types.iter().any(|kind| kind == closed),
            "{closed}: {types:?}"
        );
    }

    for path in [
        format!("/api/v1/patients/{unassigned_patient_id}/orders"),
        format!("/api/v1/patients/{unassigned_patient_id}/timeline"),
    ] {
        let (status, body) = json_request(&app, "GET", &path, &bearer, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
    }
}

async fn seed_case(pool: &PgPool, patient_id: Uuid, manager_id: Uuid, tag: &str, reason: &str) {
    sqlx::query(
        r#"INSERT INTO cases (case_id, patient_id, manager_id, status, hauptanfragegrund)
           VALUES ($1, $2, $3, 'open', $4)"#,
    )
    .bind(format!("C-{tag}"))
    .bind(patient_id)
    .bind(manager_id)
    .bind(reason)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_order_with_invoice(
    pool: &PgPool,
    patient_id: Uuid,
    created_by: Uuid,
    tag: &str,
    supporting_document_ids: &[Uuid],
) -> (Uuid, Uuid) {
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
    let line_items = supporting_document_ids
        .iter()
        .map(|document_id| {
            json!({
                "description": "Clinic fee",
                "quantity": "1",
                "unit_price": "100.00",
                "vat_rate": "0",
                "line_net": "100.00",
                "line_vat": "0.00",
                "line_gross": "100.00",
                "external_document_id": document_id,
            })
        })
        .collect::<Vec<_>>();
    let invoice_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO invoices (
                order_id, patient_id, invoice_number, invoice_type, status,
                issued_at, due_date, total_net, total_vat, total_gross,
                paid_amount, line_items, portal_visible, created_by
           ) VALUES (
                $1, $2, $3, 'final', 'sent', now(), CURRENT_DATE + 14,
                200, 0, 200, 0, $4, true, $5
           ) RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(format!("INV-{tag}"))
    .bind(Value::Array(line_items))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap();
    (order_id, invoice_id)
}

fn timeline_entity_types(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["entity_type"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn timeline_contains_entity(body: &Value, entity_id: Uuid) -> bool {
    body["items"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["entity_id"] == entity_id.to_string())
    })
}

#[tokio::test]
async fn billing_reads_no_appointments_or_medical_data_in_the_patient_card() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("patient-billing-medical");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let medical_title = format!("Hematology review {tag}");
    let service_title = format!("Airport transfer {tag}");
    let medical_appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        admin_id,
        "medical",
        &medical_title,
        "2026-04-15",
    )
    .await;
    let service_appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        admin_id,
        "non_medical",
        &service_title,
        "2026-04-16",
    )
    .await;
    let anamnesis = format!("Recurring chest pain {tag}");
    seed_case(&pool, patient_id, admin_id, &tag, &anamnesis).await;
    let medical_document_id =
        seed_document(&pool, patient_id, admin_id, &format!("{tag}-mri"), true).await;
    let general_document_id = seed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("{tag}-general"),
        false,
    )
    .await;
    let medical_document_name = format!("Document {tag}-mri");
    let (order_id, invoice_id) = seed_order_with_invoice(
        &pool,
        patient_id,
        admin_id,
        &tag,
        &[medical_document_id, general_document_id],
    )
    .await;
    let billing_id = seed_staff_user(&pool, &tag, "billing").await;
    let billing = auth_header_for(billing_id, "billing");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/appointments"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(!body.to_string().contains(&medical_title), "{body}");

    let timeline_path = format!("/api/v1/patients/{patient_id}/timeline");
    let (status, body) = json_request(&app, "GET", &timeline_path, &billing, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let entity_types = timeline_entity_types(&body);
    assert!(timeline_contains_entity(&body, order_id), "{body}");
    assert!(timeline_contains_entity(&body, invoice_id), "{body}");
    assert!(
        timeline_contains_entity(&body, general_document_id),
        "{body}"
    );
    assert!(
        !timeline_contains_entity(&body, medical_document_id),
        "{body}"
    );
    assert!(
        !timeline_contains_entity(&body, medical_appointment_id),
        "{body}"
    );
    assert!(
        !timeline_contains_entity(&body, service_appointment_id),
        "{body}"
    );
    assert!(
        !entity_types
            .iter()
            .any(|kind| kind == "appointment" || kind == "case")
    );
    let text = body.to_string();
    let clinic_name = format!("Clinic {tag}");
    for secret in [
        medical_title.as_str(),
        service_title.as_str(),
        anamnesis.as_str(),
        medical_document_name.as_str(),
        clinic_name.as_str(),
        "anamnesis",
    ] {
        assert!(!text.contains(secret), "{secret} leaked: {body}");
    }
    for query in [
        "entity_type=appointment",
        "entity_type=case",
        "category=medical",
        "category=anamnesis",
        "search=Hematology",
        "search=chest",
    ] {
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("{timeline_path}?{query}"),
            &billing,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{query}: {body}");
        assert_eq!(body["total"], 0, "{query}: {body}");
    }

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/cases"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body[0]["case_id"], format!("C-{tag}"), "{body}");
    assert_eq!(body[0]["hauptanfragegrund"], Value::Null, "{body}");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &billing,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let supporting = body["supporting_documents"].to_string();
    assert!(
        supporting.contains(&general_document_id.to_string()),
        "{body}"
    );
    assert!(
        !supporting.contains(&medical_document_id.to_string()),
        "{body}"
    );
    assert!(!supporting.contains(&medical_document_name), "{body}");

    let manager_id = seed_staff_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    for bearer in [
        auth_header_for(admin_id, "ceo"),
        auth_header_for(manager_id, "patient_manager"),
    ] {
        let (status, body) = json_request(&app, "GET", &timeline_path, &bearer, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(
            timeline_contains_entity(&body, medical_appointment_id),
            "{body}"
        );
        assert!(
            timeline_contains_entity(&body, service_appointment_id),
            "{body}"
        );
        assert!(
            timeline_contains_entity(&body, medical_document_id),
            "{body}"
        );
        let text = body.to_string();
        assert!(text.contains(&medical_title), "{body}");
        assert!(text.contains(&anamnesis), "{body}");
        assert!(text.contains(&medical_document_name), "{body}");

        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/patients/{patient_id}/appointments"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            find_resource(&body, medical_appointment_id)["title"],
            medical_title
        );

        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/patients/{patient_id}/cases"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body[0]["hauptanfragegrund"], anamnesis, "{body}");
    }
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/invoices/{invoice_id}"),
        &auth_header_for(admin_id, "ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["supporting_documents"]
            .to_string()
            .contains(&medical_document_id.to_string()),
        "{body}"
    );
}

#[allow(clippy::too_many_arguments)]
async fn seed_interpreter_appointment(
    pool: &PgPool,
    patient_id: Uuid,
    provider_id: Uuid,
    interpreter_id: Uuid,
    created_by: Uuid,
    title: &str,
    notes: &str,
    date: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO appointments (
                patient_id, provider_id, interpreter_id, appointment_type, title,
                date, time_start, time_end, location, notes, status, created_by
           ) VALUES ($1, $2, $3, 'medical', $4, $5::date, '09:00', '10:00',
                     'Clinic entrance B', $6, 'confirmed', $7)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(interpreter_id)
    .bind(title)
    .bind(date)
    .bind(notes)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_appointment_document(
    pool: &PgPool,
    patient_id: Uuid,
    appointment_id: Uuid,
    uploaded_by: Uuid,
    tag: &str,
) -> Uuid {
    let document_id = seed_document(pool, patient_id, uploaded_by, tag, false).await;
    sqlx::query("UPDATE documents SET appointment_id = $2 WHERE id = $1")
        .bind(document_id)
        .bind(appointment_id)
        .execute(pool)
        .await
        .unwrap();
    document_id
}

#[tokio::test]
async fn interpreter_sees_only_its_own_appointments_of_an_assigned_patient() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("interpreter-own-appointments");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let interpreter_id = seed_staff_user(&pool, &format!("{tag}-a"), "interpreter").await;
    let other_interpreter_id = seed_staff_user(&pool, &format!("{tag}-b"), "interpreter").await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;
    seed_patient_assignment(&pool, patient_id, other_interpreter_id, admin_id).await;

    let own_notes = format!("Own briefing {tag}");
    let other_notes = format!("Other interpreter note {tag}");
    let own_appointment_id = seed_interpreter_appointment(
        &pool,
        patient_id,
        provider_id,
        interpreter_id,
        admin_id,
        &format!("Own visit {tag}"),
        &own_notes,
        "2026-05-04",
    )
    .await;
    let other_appointment_id = seed_interpreter_appointment(
        &pool,
        patient_id,
        provider_id,
        other_interpreter_id,
        admin_id,
        &format!("Other visit {tag}"),
        &other_notes,
        "2026-05-05",
    )
    .await;
    let own_document_id = seed_appointment_document(
        &pool,
        patient_id,
        own_appointment_id,
        admin_id,
        &format!("{tag}-own"),
    )
    .await;
    let other_document_id = seed_appointment_document(
        &pool,
        patient_id,
        other_appointment_id,
        admin_id,
        &format!("{tag}-other"),
    )
    .await;
    let bearer = auth_header_for(interpreter_id, "interpreter");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments?patient_id={patient_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        response_contains_resource(&body, own_appointment_id),
        "{body}"
    );
    assert!(
        !response_contains_resource(&body, other_appointment_id),
        "{body}"
    );

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{own_appointment_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["patient_name"], format!("First {tag} Last {tag}"));
    assert_eq!(detail["location"], "Clinic entrance B");
    assert_eq!(detail["time_start"], "09:00");
    assert_eq!(detail["notes"], own_notes);

    for path in [
        format!("/api/v1/appointments/{other_appointment_id}"),
        format!("/api/v1/appointments/{other_appointment_id}/report"),
        format!("/api/v1/appointments/{other_appointment_id}/communications"),
        format!("/api/v1/appointments/{other_appointment_id}/reminders"),
        format!("/api/v1/patients/{patient_id}/timeline"),
        format!("/api/v1/patients/{patient_id}/orders"),
    ] {
        let (status, body) = json_request(&app, "GET", &path, &bearer, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
        assert!(!body.to_string().contains(&other_notes), "{path}: {body}");
    }

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/appointments"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        response_contains_resource(&body, own_appointment_id),
        "{body}"
    );
    assert!(
        !response_contains_resource(&body, other_appointment_id),
        "{body}"
    );

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/documents"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(response_contains_resource(&body, own_document_id), "{body}");
    assert!(
        !response_contains_resource(&body, other_document_id),
        "{body}"
    );

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/documents/{other_document_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let manager_id = seed_staff_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments?patient_id={patient_id}"),
        &auth_header_for(manager_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        response_contains_resource(&body, own_appointment_id),
        "{body}"
    );
    assert!(
        response_contains_resource(&body, other_appointment_id),
        "{body}"
    );
}

async fn seed_pending_report(pool: &PgPool, appointment_id: Uuid, interpreter_id: Uuid) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO interpreter_reports (appointment_id, interpreter_id, hours, report_text)
           VALUES ($1, $2, 1.5, 'Visit went as planned')
           RETURNING id"#,
    )
    .bind(appointment_id)
    .bind(interpreter_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn interpreter_team_lead_reviews_team_reports_without_patient_assignment() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("teamlead-team-reports");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let interpreter_id = seed_staff_user(&pool, &format!("{tag}-i"), "interpreter").await;
    let teamlead_id = seed_staff_user(&pool, &format!("{tag}-t"), "teamlead_interpreter").await;
    seed_patient_assignment(&pool, patient_id, interpreter_id, admin_id).await;

    let approved_visit = seed_interpreter_appointment(
        &pool,
        patient_id,
        provider_id,
        interpreter_id,
        admin_id,
        &format!("Team visit {tag}"),
        "Briefing",
        "2026-05-04",
    )
    .await;
    let rejected_visit = seed_interpreter_appointment(
        &pool,
        patient_id,
        provider_id,
        interpreter_id,
        admin_id,
        &format!("Second team visit {tag}"),
        "Briefing",
        "2026-05-06",
    )
    .await;
    let unrelated_visit = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        admin_id,
        "medical",
        &format!("Visit without interpreter {tag}"),
        "2026-05-07",
    )
    .await;
    let approved_report = seed_pending_report(&pool, approved_visit, interpreter_id).await;
    let rejected_report = seed_pending_report(&pool, rejected_visit, interpreter_id).await;
    let bearer = auth_header_for(teamlead_id, "teamlead_interpreter");

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments?patient_id={patient_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(response_contains_resource(&body, approved_visit), "{body}");
    assert!(response_contains_resource(&body, rejected_visit), "{body}");
    assert!(
        !response_contains_resource(&body, unrelated_visit),
        "{body}"
    );
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{unrelated_visit}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let (status, report) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{approved_visit}/report"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["approval_status"], "pending");

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{approved_visit}/report/approve"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["report_id"], approved_report.to_string());

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{rejected_visit}/report/reject"),
        &bearer,
        Some(json!({ "notes": "Please split the hours" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["report_id"], rejected_report.to_string());

    let statuses: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, approval_status FROM interpreter_reports WHERE id = ANY($1) ORDER BY id",
    )
    .bind(vec![approved_report, rejected_report])
    .fetch_all(&pool)
    .await
    .unwrap();
    for (id, status) in statuses {
        let expected = if id == approved_report {
            "approved"
        } else {
            "rejected"
        };
        assert_eq!(status, expected, "{id}");
    }

    let replan_visit = seed_interpreter_appointment(
        &pool,
        patient_id,
        provider_id,
        interpreter_id,
        admin_id,
        &format!("Visit to re-plan {tag}"),
        "Briefing",
        "2026-05-11",
    )
    .await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{replan_visit}/interpreter-response"),
        &auth_header_for(interpreter_id, "interpreter"),
        Some(json!({ "response": "declined", "comment": "Booked elsewhere" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let decline_notices: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM user_notifications
           WHERE user_id = $1 AND kind = 'interpreter_booking_declined' AND entity_id = $2"#,
    )
    .bind(teamlead_id)
    .bind(replan_visit)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(decline_notices, 1);

    let replacement_id = seed_staff_user(&pool, &format!("{tag}-r"), "interpreter").await;
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{replan_visit}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["can_assign_interpreter"], true, "{detail}");
    assert_eq!(detail["can_edit"], false, "{detail}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{replan_visit}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": replacement_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let booked: (Option<Uuid>, Option<String>) = sqlx::query_as(
        "SELECT interpreter_id, interpreter_response FROM appointments WHERE id = $1",
    )
    .bind(replan_visit)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(booked, (Some(replacement_id), Some("pending".to_string())));

    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{replan_visit}/update"),
        &bearer,
        Some(json!({
            "title": "Renamed by the team lead",
            "date": "2026-05-12",
            "interpreter_id": replacement_id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{replan_visit}/status"),
        &bearer,
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let unchanged: (String, String) =
        sqlx::query_as("SELECT title, status FROM appointments WHERE id = $1")
            .bind(replan_visit)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        unchanged,
        (format!("Visit to re-plan {tag}"), "confirmed".to_string())
    );
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{unrelated_visit}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": replacement_id })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let needing_order: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
           VALUES ($1, $2, 'execution', 'active', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}-need"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO order_planning_preparation (order_id, interpreter_required)
           VALUES ($1, true)
           ON CONFLICT (order_id) DO UPDATE SET interpreter_required = true"#,
    )
    .bind(needing_order)
    .execute(&pool)
    .await
    .unwrap();
    let awaiting_visit = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        admin_id,
        "medical",
        &format!("Visit awaiting an interpreter {tag}"),
        "2026-05-13",
    )
    .await;
    sqlx::query("UPDATE appointments SET order_id = $2 WHERE id = $1")
        .bind(awaiting_visit)
        .bind(needing_order)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments?patient_id={patient_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(response_contains_resource(&body, awaiting_visit), "{body}");
    assert!(
        !response_contains_resource(&body, unrelated_visit),
        "{body}"
    );
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{awaiting_visit}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["can_assign_interpreter"], true, "{detail}");
    assert_eq!(detail["can_edit"], false, "{detail}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{awaiting_visit}/update"),
        &bearer,
        Some(json!({ "title": "Renamed by the team lead", "date": "2026-05-14" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{awaiting_visit}/status"),
        &bearer,
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{awaiting_visit}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": replacement_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let first_booking: Option<Uuid> =
        sqlx::query_scalar("SELECT interpreter_id FROM appointments WHERE id = $1")
            .bind(awaiting_visit)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(first_booking, Some(replacement_id));

    let marked_title = format!("Marked visit without order {tag}");
    let marked_visit = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        admin_id,
        "medical",
        &marked_title,
        "2026-05-15",
    )
    .await;
    let unmarked_visit = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        admin_id,
        "medical",
        &format!("Unmarked visit without order {tag}"),
        "2026-05-16",
    )
    .await;
    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{marked_visit}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{marked_visit}/update"),
        &auth_header_for(admin_id, "ceo"),
        Some(json!({
            "provider_id": provider_id,
            "title": marked_title,
            "date": "2026-05-15",
            "interpreter_needed": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stored_mark: Option<bool> =
        sqlx::query_scalar("SELECT interpreter_needed FROM appointments WHERE id = $1")
            .bind(marked_visit)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored_mark, Some(true));
    let untouched_mark: Option<bool> =
        sqlx::query_scalar("SELECT interpreter_needed FROM appointments WHERE id = $1")
            .bind(unmarked_visit)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(untouched_mark, None);
    let declined_need_visit = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        admin_id,
        "medical",
        &format!("Order visit without the need {tag}"),
        "2026-05-17",
    )
    .await;
    sqlx::query("UPDATE appointments SET order_id = $2, interpreter_needed = false WHERE id = $1")
        .bind(declined_need_visit)
        .bind(needing_order)
        .execute(&pool)
        .await
        .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments?patient_id={patient_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(response_contains_resource(&body, marked_visit), "{body}");
    assert!(!response_contains_resource(&body, unmarked_visit), "{body}");
    assert!(
        !response_contains_resource(&body, declined_need_visit),
        "{body}"
    );
    assert_eq!(
        find_resource(&body, marked_visit)["interpreter_needed"],
        true,
        "{body}"
    );
    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{marked_visit}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["interpreter_needed"], true, "{detail}");
    assert_eq!(detail["can_assign_interpreter"], true, "{detail}");
    assert_eq!(detail["can_edit"], false, "{detail}");
    for hidden_visit in [unmarked_visit, declined_need_visit] {
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/appointments/{hidden_visit}"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        let (status, body) = json_request(
            &app,
            "POST",
            &format!("/api/v1/appointments/{hidden_visit}/assign-interpreter"),
            &bearer,
            Some(json!({ "interpreter_id": replacement_id })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{marked_visit}/update"),
        &bearer,
        Some(json!({
            "provider_id": provider_id,
            "title": "Renamed by the team lead",
            "date": "2026-05-15",
            "interpreter_needed": false,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{marked_visit}/assign-interpreter"),
        &bearer,
        Some(json!({ "interpreter_id": replacement_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let marked_booking: Option<Uuid> =
        sqlx::query_scalar("SELECT interpreter_id FROM appointments WHERE id = $1")
            .bind(marked_visit)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(marked_booking, Some(replacement_id));

    let other_visit = seed_interpreter_appointment(
        &pool,
        patient_id,
        provider_id,
        interpreter_id,
        admin_id,
        &format!("Third team visit {tag}"),
        "Briefing",
        "2026-05-08",
    )
    .await;
    seed_pending_report(&pool, other_visit, interpreter_id).await;
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/appointments/{other_visit}/report/approve"),
        &auth_header_for(interpreter_id, "interpreter"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn ceo_assistant_reads_every_patient_tab_read_only() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("patient-assistant-tabs");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let medical_title = format!("Cardiology consult {tag}");
    let medical_appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        admin_id,
        "medical",
        &medical_title,
        "2026-04-15",
    )
    .await;
    seed_case(
        &pool,
        patient_id,
        admin_id,
        &tag,
        &format!("Chest pain {tag}"),
    )
    .await;
    let (order_id, invoice_id) =
        seed_order_with_invoice(&pool, patient_id, admin_id, &tag, &[]).await;
    let manager_id = seed_staff_user(&pool, &tag, "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    let assistant_id = seed_staff_user(&pool, &tag, "ceo_assistant").await;
    let assistant = auth_header_for(assistant_id, "ceo_assistant");

    for tab in [
        "appointments",
        "orders",
        "timeline",
        "assignments",
        "cases",
        "relations",
        "workflow-checklist",
        "document-alerts",
        "recheck",
        "symptoms",
        "pain",
        "card-entries",
        "medical-orders",
        "risk-scores",
        "clinical-document-imports",
        "medication-import-history",
        "clinical",
        "interpreter-history",
        "label",
    ] {
        let path = format!("/api/v1/patients/{patient_id}/{tab}");
        let (status, body) = json_request(&app, "GET", &path, &assistant, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }

    let (_, appointments) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/appointments"),
        &assistant,
        None,
    )
    .await;
    let medical = find_resource(&appointments, medical_appointment_id);
    assert_eq!(medical["title"], medical_title, "{medical}");
    assert_eq!(medical["is_blocked"], false);
    let (_, orders) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/orders"),
        &assistant,
        None,
    )
    .await;
    assert!(response_contains_resource(&orders, order_id), "{orders}");
    let (_, timeline) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline"),
        &assistant,
        None,
    )
    .await;
    assert!(timeline_contains_entity(&timeline, order_id), "{timeline}");
    assert!(
        timeline_contains_entity(&timeline, invoice_id),
        "{timeline}"
    );
    assert!(
        timeline_contains_entity(&timeline, medical_appointment_id),
        "{timeline}"
    );
    assert!(timeline.to_string().contains(&medical_title), "{timeline}");
    let (_, curators) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/assignments"),
        &assistant,
        None,
    )
    .await;
    assert!(
        curators.to_string().contains(&manager_id.to_string()),
        "{curators}"
    );

    for (path, body) in [
        (
            format!("/api/v1/patients/{patient_id}/assign"),
            json!({ "user_id": assistant_id }),
        ),
        (
            format!("/api/v1/patients/{patient_id}/symptoms"),
            json!({ "items": [] }),
        ),
        (
            format!("/api/v1/patients/{patient_id}/pain"),
            json!({ "items": [] }),
        ),
        (
            format!("/api/v1/patients/{patient_id}/risk-scores"),
            json!({ "computed_at": "2026-10-12T10:00:00Z", "score_type": "other", "score_value": 1.0 }),
        ),
        (
            format!("/api/v1/patients/{patient_id}/workflow-checklist"),
            json!({ "item_text": "Assistant item" }),
        ),
        (
            format!("/api/v1/patients/{patient_id}/update"),
            json!({ "notes": "Assistant note" }),
        ),
        (
            format!("/api/v1/patients/{patient_id}/interpreter-preferences"),
            json!({ "interpreter_id": manager_id, "preference": "preferred" }),
        ),
    ] {
        let (status, response) = json_request(&app, "POST", &path, &assistant, Some(body)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {response}");
    }
}

async fn seed_typed_document(
    pool: &PgPool,
    patient_id: Uuid,
    uploaded_by: Uuid,
    tag: &str,
    art: &str,
    category: &str,
    ursprung: Option<&str>,
) -> Uuid {
    let document_id = seed_document(pool, patient_id, uploaded_by, tag, false).await;
    sqlx::query("UPDATE documents SET art = $2, category = $3, ursprung = $4 WHERE id = $1")
        .bind(document_id)
        .bind(art)
        .bind(category)
        .bind(ursprung)
        .execute(pool)
        .await
        .unwrap();
    document_id
}

async fn timeline_text(app: &axum::Router, patient_id: Uuid, bearer: &str) -> String {
    let (status, body) = json_request(
        app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/timeline?limit=200"),
        bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body.to_string()
}

#[tokio::test]
async fn assigned_team_lead_reads_only_the_interpreter_part_of_a_patient() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("round6-teamlead");
    let teamlead_id = seed_staff_user(&pool, &format!("{tag}-t"), "teamlead_interpreter").await;
    let interpreter_id = seed_staff_user(&pool, &format!("{tag}-i"), "interpreter").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_patient_assignment(&pool, patient_id, teamlead_id, admin_id).await;
    let bearer = auth_header_for(teamlead_id, "teamlead_interpreter");

    let payer_scan = seed_typed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("{tag}-payer-scan"),
        "payer_identity",
        "identity",
        None,
    )
    .await;
    let gwg_sheet = seed_typed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("{tag}-gwg-sheet"),
        "gwg_identification",
        "administrative",
        None,
    )
    .await;
    let consent = seed_typed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("{tag}-consent"),
        "confidentiality_release",
        "consent",
        None,
    )
    .await;
    let interpreter_upload = seed_typed_document(
        &pool,
        patient_id,
        interpreter_id,
        &format!("{tag}-upload"),
        "other",
        "general",
        Some("interpreter_upload"),
    )
    .await;
    let translation_source = seed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("{tag}-translation-source"),
        false,
    )
    .await;
    sqlx::query(
        r#"INSERT INTO document_translation_requests (
               document_id, patient_id, requested_language, requested_by
           ) VALUES ($1, $2, 'de', $3)"#,
    )
    .bind(translation_source)
    .bind(patient_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, list) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/documents"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let listed: Vec<String> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_string())
        .collect();
    assert!(listed.contains(&interpreter_upload.to_string()), "{list}");
    assert!(listed.contains(&translation_source.to_string()), "{list}");
    for closed in [payer_scan, gwg_sheet, consent] {
        assert!(!listed.contains(&closed.to_string()), "{list}");
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/documents/{closed}"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }

    for path in [
        "clinical",
        "vitals",
        "lab-results",
        "impfstatus",
        "vaccinations",
        "clinical.pdf",
    ] {
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/patients/{patient_id}/{path}"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
    }

    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (
               order_number, patient_id, phase, status, needs_description,
               total_estimated, created_by
           ) VALUES ($1, $2, 'execution', 'active', 'Tumorverdacht', 900, $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO order_leistungen (order_id, description, quantity, unit_price)
           VALUES ($1, 'MRT onkologische Abklaerung', 1, 900)"#,
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, orders) = json_request(
        &app,
        "GET",
        &format!("/api/v1/patients/{patient_id}/orders"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{orders}");
    assert_eq!(orders[0]["id"], order_id.to_string());
    assert_eq!(orders[0]["needs_description"], Value::Null);
    assert_eq!(orders[0]["total_estimated"], Value::Null);
    assert_eq!(orders[0]["total_actual"], Value::Null);

    sqlx::query(
        r#"INSERT INTO cases (case_id, patient_id, hauptanfragegrund, manager_id)
           VALUES ($1, $2, 'Anamnese Tumorverdacht', $3)"#,
    )
    .bind(format!("CASE-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    let timeline = timeline_text(&app, patient_id, &bearer).await;
    for hidden in [
        "Tumorverdacht",
        "MRT onkologische",
        "payer-scan",
        "gwg-sheet",
        &format!("Document {tag}-consent"),
    ] {
        assert!(!timeline.contains(hidden), "{hidden} in {timeline}");
    }
    assert!(timeline.contains(&format!("ORD-{tag}")), "{timeline}");
    assert!(timeline.contains(&format!("{tag}-upload")), "{timeline}");

    let manager_id = seed_staff_user(&pool, &format!("{tag}-m"), "patient_manager").await;
    seed_patient_assignment(&pool, patient_id, manager_id, admin_id).await;
    let manager = timeline_text(
        &app,
        patient_id,
        &auth_header_for(manager_id, "patient_manager"),
    )
    .await;
    assert!(manager.contains("Tumorverdacht"), "{manager}");
    assert!(manager.contains(&format!("{tag}-consent")), "{manager}");
}

#[tokio::test]
async fn interpreter_reads_only_name_type_and_phone_of_a_relation() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("t6-08-relations");
    let interpreter_id = seed_staff_user(&pool, &format!("{tag}-i"), "interpreter").await;
    let teamlead_id = seed_staff_user(&pool, &format!("{tag}-t"), "teamlead_interpreter").await;
    let concierge_id = seed_staff_user(&pool, &format!("{tag}-c"), "concierge").await;
    let manager_id = seed_staff_user(&pool, &format!("{tag}-m"), "patient_manager").await;
    let guardian_id = seed_staff_user(&pool, &format!("{tag}-g"), "patient").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    // Both relatives are patients every reader may open, so only the
    // projection keeps their link and the link suggestion back.
    let linked_tag = format!("{tag}-linked");
    let namesake_tag = format!("{tag}-namesake");
    let linked_patient_id = seed_patient(&pool, admin_id, &linked_tag).await;
    let namesake_patient_id = seed_patient(&pool, admin_id, &namesake_tag).await;
    for user_id in [interpreter_id, teamlead_id, concierge_id, manager_id] {
        for assigned_patient in [patient_id, linked_patient_id, namesake_patient_id] {
            seed_patient_assignment(&pool, assigned_patient, user_id, admin_id).await;
        }
    }
    seed_patient_assignment(&pool, patient_id, guardian_id, admin_id).await;
    let guardian_email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(guardian_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let linked_relation_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patient_relations (
               patient_id, related_patient_id, related_name, relation_type, is_organisation
           ) VALUES ($1, $2, 'Linked relative', 'sibling', false)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(linked_patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let namesake_relation_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patient_relations (patient_id, related_name, relation_type, birth_date)
           VALUES ($1, $2, 'parent', DATE '1990-01-01')
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(format!("First {namesake_tag} Last {namesake_tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let relation_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patient_relations (
               patient_id, related_name, relation_type, is_emergency_contact, phone, notes,
               email, address_supplement, address_street, address_zip, address_city,
               address_country, is_default_payer, birth_date, citizenships
           ) VALUES ($1, 'Hans Zahler', 'spouse', true, '+49 30 5550100', 'Zahlt nur per Ueberweisung',
                     'hans.zahler@example.com', 'Hinterhaus, 2. OG', 'Zahlerweg 7', '10115',
                     'Berlin', 'DE', true, DATE '1975-02-03', ARRAY['DE', 'AT'])
           RETURNING id"#,
    )
    .bind(patient_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let path = format!("/api/v1/patients/{patient_id}/relations");
    let assignments_path = format!("/api/v1/patients/{patient_id}/assignments");

    for (user_id, role) in [
        (interpreter_id, "interpreter"),
        (teamlead_id, "teamlead_interpreter"),
        (concierge_id, "concierge"),
    ] {
        let (status, body) =
            json_request(&app, "GET", &path, &auth_header_for(user_id, role), None).await;
        assert_eq!(status, StatusCode::OK, "{role}: {body}");
        let rows = body.as_array().unwrap();
        assert_eq!(rows.len(), 3, "{role}: {body}");
        for row in rows {
            let mut keys: Vec<&str> = row
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            keys.sort_unstable();
            assert_eq!(
                keys,
                [
                    "created_at",
                    "id",
                    "is_emergency_contact",
                    "patient_id",
                    "phone",
                    "related_display_name",
                    "related_name",
                    "relation_type",
                ],
                "{role}: {body}"
            );
        }
        assert_eq!(rows[0]["id"], relation_id.to_string());
        assert_eq!(rows[0]["related_name"], "Hans Zahler");
        assert_eq!(rows[0]["relation_type"], "spouse");
        assert_eq!(rows[0]["phone"], "+49 30 5550100");
        assert_eq!(rows[0]["is_emergency_contact"], true);
        let text = body.to_string();
        for closed in [
            "hans.zahler@example.com",
            "Hinterhaus",
            "Zahlerweg",
            "Ueberweisung",
            "1975-02-03",
            "is_default_payer",
            "citizenships",
            "1990-01-01",
            "related_patient_id",
            "related_patient_pid",
            "is_organisation",
            "link_suggestion",
        ] {
            assert!(!text.contains(closed), "{role}: {closed} in {body}");
        }
        for other_patient in [linked_patient_id, namesake_patient_id] {
            assert!(!text.contains(&other_patient.to_string()), "{role}: {body}");
        }

        let (status, assignments) = json_request(
            &app,
            "GET",
            &assignments_path,
            &auth_header_for(user_id, role),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{role}: {assignments}");
        let assignments = assignments.to_string();
        assert!(
            assignments.contains(&guardian_id.to_string()),
            "{role}: {assignments}"
        );
        // The contact-only projection covers the relations list alone; here
        // the patient e-mail field policy of the role decides, as before.
        assert_eq!(
            assignments.contains(&guardian_email),
            role != "interpreter",
            "{role}: {assignments}"
        );
    }

    let (status, body) = json_request(
        &app,
        "GET",
        &path,
        &auth_header_for(manager_id, "patient_manager"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body[0]["email"], "hans.zahler@example.com", "{body}");
    assert_eq!(body[0]["address_supplement"], "Hinterhaus, 2. OG", "{body}");
    assert_eq!(body[0]["address_street"], "Zahlerweg 7", "{body}");
    assert_eq!(body[0]["notes"], "Zahlt nur per Ueberweisung", "{body}");
    assert_eq!(body[0]["is_default_payer"], true, "{body}");
    assert_eq!(body[0]["birth_date"], "1975-02-03", "{body}");
    assert_eq!(body[0]["citizenships"], json!(["DE", "AT"]), "{body}");
    let row_of = |relation: Uuid| {
        body.as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == relation.to_string())
            .unwrap_or_else(|| panic!("{relation} in {body}"))
    };
    let linked = row_of(linked_relation_id);
    assert_eq!(
        linked["related_patient_id"],
        linked_patient_id.to_string(),
        "{body}"
    );
    assert_eq!(
        linked["related_patient_pid"],
        format!("PT-{linked_tag}"),
        "{body}"
    );
    assert_eq!(linked["is_organisation"], false, "{body}");
    assert_eq!(
        row_of(namesake_relation_id)["link_suggestion"]["patient_id"],
        namesake_patient_id.to_string(),
        "{body}"
    );

    let (status, assignments) = json_request(
        &app,
        "GET",
        &assignments_path,
        &auth_header_for(admin_id, "ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{assignments}");
    assert!(
        assignments.to_string().contains(&guardian_email),
        "{assignments}"
    );
}

#[tokio::test]
async fn billing_timeline_names_no_consent_or_gwg_document() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("round6-billing");
    let billing_id = seed_staff_user(&pool, &format!("{tag}-b"), "billing").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    seed_typed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("{tag}-consent"),
        "confidentiality_release",
        "consent",
        None,
    )
    .await;
    seed_typed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("{tag}-gwg-sheet"),
        "gwg_identification",
        "administrative",
        None,
    )
    .await;
    seed_typed_document(
        &pool,
        patient_id,
        admin_id,
        &format!("{tag}-passport"),
        "passport",
        "identity",
        None,
    )
    .await;
    sqlx::query(
        r#"INSERT INTO consent_records (patient_id, consent_type, granted, granted_at, user_id)
           VALUES ($1, 'data_processing', true, now(), $2)"#,
    )
    .bind(patient_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let timeline = timeline_text(&app, patient_id, &auth_header_for(billing_id, "billing")).await;
    assert!(!timeline.contains(&format!("{tag}-consent")), "{timeline}");
    assert!(
        !timeline.contains(&format!("{tag}-gwg-sheet")),
        "{timeline}"
    );
    assert!(!timeline.contains("Consent:"), "{timeline}");
    assert!(timeline.contains(&format!("{tag}-passport")), "{timeline}");
}

#[tokio::test]
async fn sales_cannot_change_the_lead_healthcare_consent() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("round6-consent");
    let sales_id = seed_staff_user(&pool, &format!("{tag}-s"), "sales").await;
    let lead_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, email, consent_healthcare, created_by)
           VALUES ('Ready', 'Lead', $1, true, $2)
           RETURNING id"#,
    )
    .bind(format!("{tag}@example.com"))
    .bind(sales_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let sales = auth_header_for(sales_id, "sales");
    let path = format!("/api/v1/leads/{lead_id}/update");

    let (status, body) = json_request(
        &app,
        "POST",
        &path,
        &sales,
        Some(json!({ "consent_healthcare": false })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let stored: bool = sqlx::query_scalar("SELECT consent_healthcare FROM leads WHERE id = $1")
        .bind(lead_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(stored);

    let (status, body) = json_request(
        &app,
        "POST",
        &path,
        &sales,
        Some(json!({ "consent_healthcare": true, "phone": "+49 30 1234567" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = json_request(
        &app,
        "POST",
        &path,
        &auth_header_for(admin_id, "ceo"),
        Some(json!({ "consent_healthcare": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let audited: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM audit_log
           WHERE entity_type = 'lead' AND entity_id = $1
             AND action = 'lead_healthcare_consent_revoked'"#,
    )
    .bind(lead_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
}

#[tokio::test]
async fn ceo_assistant_opens_appointment_detail_and_order_pipeline() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("round6-assistant");
    let assistant_id = seed_staff_user(&pool, &format!("{tag}-a"), "ceo_assistant").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let provider_id = seed_provider(&pool, &tag).await;
    let appointment_id = seed_appointment(
        &pool,
        patient_id,
        provider_id,
        admin_id,
        "medical",
        "Follow-up",
        "2026-11-02",
    )
    .await;
    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (order_number, patient_id, phase, status, created_by)
           VALUES ($1, $2, 'execution', 'active', $3)
           RETURNING id"#,
    )
    .bind(format!("ORD-{tag}"))
    .bind(patient_id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let bearer = auth_header_for(assistant_id, "ceo_assistant");

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/appointments/{appointment_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["can_edit"], json!(false));
    for path in [
        format!("/api/v1/appointments/{appointment_id}/reminders"),
        format!("/api/v1/appointments/{appointment_id}/communications"),
        format!("/api/v1/appointments/{appointment_id}/checklist"),
        format!("/api/v1/appointments/{appointment_id}/report"),
        format!("/api/v1/tasks?appointment_id={appointment_id}"),
        format!("/api/v1/orders/{order_id}/workflow-checklist"),
    ] {
        let (status, body) = json_request(&app, "GET", &path, &bearer, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }
    let (status, body) = json_request(
        &app,
        "POST",
        &format!("/api/v1/orders/{order_id}/workflow-checklist"),
        &bearer,
        Some(json!({ "item_text": "Refused", "checklist_key": "general" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn creating_a_patient_twice_warns_with_the_number_of_the_existing_one() {
    let Some((app, pool, admin_id)) = test_context().await else {
        return;
    };
    let tag = unique_tag("duplicate-patient");
    let existing = seed_patient(&pool, admin_id, &tag).await;
    let manager_id = seed_staff_user(&pool, &tag, "patient_manager").await;
    let manager = auth_header_for(manager_id, "patient_manager");
    let ceo = auth_header_for(admin_id, "ceo");
    let payload = |birth_date: &str, check_duplicates: bool| {
        json!({
            "first_name": format!("  first {tag} "),
            "last_name": format!("LAST {tag}"),
            "birth_date": birth_date,
            "gender": "female",
            "check_duplicates": check_duplicates,
        })
    };

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &manager,
        Some(payload("1990-01-01", true)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "patient_possible_duplicate", "{body}");
    let duplicates = body["duplicates"].as_array().expect("duplicates");
    assert_eq!(duplicates.len(), 1, "{body}");
    assert_eq!(duplicates[0]["patient_id"], format!("PT-{tag}"));
    assert_eq!(duplicates[0]["name"], format!("First {tag} Last {tag}"));
    let mut keys: Vec<&str> = duplicates[0]
        .as_object()
        .expect("duplicate")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["name", "patient_id"], "{body}");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &ceo,
        Some(payload("1990-01-01", true)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["duplicates"][0]["id"], existing.to_string(), "{body}");

    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &manager,
        Some(payload("1991-02-03", true)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = json_request(
        &app,
        "POST",
        "/api/v1/patients",
        &manager,
        Some(payload("1990-01-01", false)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}
