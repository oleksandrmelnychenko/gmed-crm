use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";

async fn test_context() -> Option<(axum::Router, PgPool, Uuid, String)> {
    let ctx = support::suite_context(TEST_SECRET).await?;
    let bearer = auth_header_for(ctx.admin_id, "ceo");
    Some((ctx.app, ctx.pool, ctx.admin_id, bearer))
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

fn auth_header_for(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

fn unique_tag(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

async fn seed_provider_with_type(
    pool: &PgPool,
    tag: &str,
    provider_type: &str,
    country: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO providers (name, provider_type, address_city, fachbereich, address_country)
           VALUES ($1, $2, $3, 'General', $4)
           RETURNING id"#,
    )
    .bind(format!("Clinic {tag}"))
    .bind(provider_type)
    .bind(format!("City {tag}"))
    .bind(country)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_insurance_provider(pool: &PgPool, name: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO insurance_providers (name)
           VALUES ($1)
           ON CONFLICT (normalized_name)
           DO UPDATE SET name = EXCLUDED.name
           RETURNING id"#,
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (
                patient_id, first_name, last_name, birth_date, gender, created_by
           ) VALUES (
                $1, $2, $3, '1990-01-01', 'diverse', $4
           ) RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("First {tag}"))
    .bind(format!("Last {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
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

async fn seed_direct_provider_rule(
    pool: &PgPool,
    user_id: Uuid,
    granted_by: Uuid,
    provider_id: Uuid,
    capability: &str,
    effect: &str,
) {
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
                user_id, granted_for_role, resource_type, scope_type,
                resource_id, capability, effect, granted_by
           ) VALUES ($1, 'concierge', 'provider', 'record', $2, $3, $4, $5)"#,
    )
    .bind(user_id)
    .bind(provider_id)
    .bind(capability)
    .bind(effect)
    .bind(granted_by)
    .execute(pool)
    .await
    .unwrap();
}

async fn assign_provider_profile(
    pool: &PgPool,
    user_id: Uuid,
    admin_id: Uuid,
    tag: &str,
    rules: &[(Uuid, &str, &str)],
) {
    let profile_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO staff_access_profiles (name, created_by)
           VALUES ($1, $2)
           RETURNING id"#,
    )
    .bind(format!("Provider ACL {tag}"))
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
    for (provider_id, capability, effect) in rules {
        sqlx::query(
            r#"INSERT INTO staff_access_profile_rules (
                    profile_id, resource_type, scope_type, resource_id,
                    capability, effect, created_by
               ) VALUES ($1, 'provider', 'record', $2, $3, $4, $5)"#,
        )
        .bind(profile_id)
        .bind(provider_id)
        .bind(capability)
        .bind(effect)
        .bind(admin_id)
        .execute(pool)
        .await
        .unwrap();
    }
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

fn provider_update_payload(name: &str, provider_type: &str) -> Value {
    json!({
        "name": name,
        "provider_type": provider_type,
    })
}

fn response_contains_provider(body: &Value, provider_id: Uuid) -> bool {
    body.as_array()
        .is_some_and(|rows| rows.iter().any(|row| row["id"] == provider_id.to_string()))
}

#[tokio::test]
async fn concierge_only_sees_medical_providers_with_explicit_view_access() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-acl-view");
    let concierge_id = seed_staff_user(&pool, &tag, "concierge").await;
    let bearer = auth_header_for(concierge_id, "concierge");
    let allowed_id =
        seed_provider_with_type(&pool, &format!("{tag}-allowed"), "medical", "Germany").await;
    let hidden_id =
        seed_provider_with_type(&pool, &format!("{tag}-hidden"), "medical", "Germany").await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers?search={tag}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!response_contains_provider(&body, allowed_id));
    assert!(!response_contains_provider(&body, hidden_id));

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{allowed_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    seed_direct_provider_rule(&pool, concierge_id, admin_id, allowed_id, "view", "allow").await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers?search={tag}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(response_contains_provider(&body, allowed_id));
    assert!(!response_contains_provider(&body, hidden_id));

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{allowed_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], allowed_id.to_string());
    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{hidden_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn concierge_medical_provider_edit_requires_separate_edit_access() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-acl-edit");
    let concierge_id = seed_staff_user(&pool, &tag, "concierge").await;
    let bearer = auth_header_for(concierge_id, "concierge");
    let provider_id = seed_provider_with_type(&pool, &tag, "medical", "Germany").await;
    seed_direct_provider_rule(&pool, concierge_id, admin_id, provider_id, "view", "allow").await;

    let denied_name = format!("Denied edit {tag}");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/update"),
        &bearer,
        Some(provider_update_payload(&denied_name, "medical")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    seed_direct_provider_rule(&pool, concierge_id, admin_id, provider_id, "edit", "allow").await;
    let updated_name = format!("Allowed edit {tag}");
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{provider_id}/update"),
        &bearer,
        Some(provider_update_payload(&updated_name, "medical")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let stored_name: String = sqlx::query_scalar("SELECT name FROM providers WHERE id = $1")
        .bind(provider_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored_name, updated_name);
}

#[tokio::test]
async fn concierge_direct_view_deny_overrides_profile_and_non_medical_baseline() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-acl-deny");
    let concierge_id = seed_staff_user(&pool, &tag, "concierge").await;
    let bearer = auth_header_for(concierge_id, "concierge");
    let medical_id =
        seed_provider_with_type(&pool, &format!("{tag}-medical"), "medical", "Germany").await;
    let non_medical_id = seed_provider_with_type(
        &pool,
        &format!("{tag}-non-medical"),
        "non_medical",
        "Germany",
    )
    .await;
    assign_provider_profile(
        &pool,
        concierge_id,
        admin_id,
        &tag,
        &[
            (medical_id, "view", "allow"),
            (non_medical_id, "view", "allow"),
        ],
    )
    .await;
    seed_direct_provider_rule(&pool, concierge_id, admin_id, medical_id, "view", "deny").await;
    seed_direct_provider_rule(
        &pool,
        concierge_id,
        admin_id,
        non_medical_id,
        "view",
        "deny",
    )
    .await;

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers?search={tag}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!response_contains_provider(&body, medical_id));
    assert!(!response_contains_provider(&body, non_medical_id));
    for provider_id in [medical_id, non_medical_id] {
        let (status, _) = json_request(
            &app,
            "GET",
            &format!("/api/v1/providers/{provider_id}"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn concierge_cannot_convert_provider_type_in_either_direction() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-acl-type");
    let concierge_id = seed_staff_user(&pool, &tag, "concierge").await;
    let bearer = auth_header_for(concierge_id, "concierge");
    let medical_id =
        seed_provider_with_type(&pool, &format!("{tag}-medical"), "medical", "Germany").await;
    let non_medical_id = seed_provider_with_type(
        &pool,
        &format!("{tag}-non-medical"),
        "non_medical",
        "Germany",
    )
    .await;
    for capability in ["view", "edit"] {
        seed_direct_provider_rule(
            &pool,
            concierge_id,
            admin_id,
            medical_id,
            capability,
            "allow",
        )
        .await;
    }

    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{medical_id}/update"),
        &bearer,
        Some(provider_update_payload("Converted medical", "non_medical")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = json_request(
        &app,
        "POST",
        &format!("/api/v1/providers/{non_medical_id}/update"),
        &bearer,
        Some(provider_update_payload("Converted non-medical", "medical")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let types: Vec<String> = sqlx::query_scalar(
        "SELECT provider_type FROM providers WHERE id = ANY($1) ORDER BY provider_type",
    )
    .bind(vec![medical_id, non_medical_id])
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(types, vec!["medical", "non_medical"]);
}

#[tokio::test]
async fn nested_medical_provider_routes_require_view_and_never_expose_patient_lists() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-acl-nested");
    let concierge_id = seed_staff_user(&pool, &tag, "concierge").await;
    let bearer = auth_header_for(concierge_id, "concierge");
    let provider_id = seed_provider_with_type(&pool, &tag, "medical", "Germany").await;
    seed_direct_provider_rule(&pool, concierge_id, admin_id, provider_id, "view", "allow").await;
    let doctor_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO provider_doctors (provider_id, name)
           VALUES ($1, $2)
           RETURNING id"#,
    )
    .bind(provider_id)
    .bind(format!("ACL doctor {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"INSERT INTO appointments (
                patient_id, provider_id, doctor_id, appointment_type,
                title, date, status, created_by
           ) VALUES (
                $1, $2, $3, 'medical',
                $4, CURRENT_DATE, 'planned', $5
           )"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(format!("ACL appointment {tag}"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}/services"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["linked_patients"], json!([]));
    assert_eq!(detail["interactions"], json!([]));
    let doctor = detail["doctors"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item["id"] == doctor_id.to_string())
        })
        .expect("selected provider doctor");
    assert_eq!(doctor["linked_patients"], json!([]));
    assert_eq!(doctor["patient_count"], 0);
    assert_eq!(doctor["appointment_count"], 0);

    let (status, doctor_detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}/doctors/{doctor_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(doctor_detail["linked_patients"], json!([]));
    assert_eq!(doctor_detail["interactions"], json!([]));
    assert_eq!(doctor_detail["patient_count"], 0);
    assert_eq!(doctor_detail["appointment_count"], 0);

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers?linked_patient_id={patient_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}/patients"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    sqlx::query(
        r#"UPDATE staff_user_access_rules
           SET effect = 'deny'
           WHERE user_id = $1
             AND resource_type = 'provider'
             AND resource_id = $2
             AND capability = 'view'
             AND revoked_at IS NULL"#,
    )
    .bind(concierge_id)
    .bind(provider_id)
    .execute(&pool)
    .await
    .unwrap();

    for path in [
        format!("/api/v1/providers/{provider_id}"),
        format!("/api/v1/providers/{provider_id}/services"),
    ] {
        let (status, _) = json_request(&app, "GET", &path, &bearer, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn concierge_cross_provider_relationship_requires_target_view_and_use() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-acl-relationship-target");
    let concierge_id = seed_staff_user(&pool, &tag, "concierge").await;
    let bearer = auth_header_for(concierge_id, "concierge");
    let source_provider_id =
        seed_provider_with_type(&pool, &format!("{tag}-source"), "medical", "Germany").await;
    let target_provider_id =
        seed_provider_with_type(&pool, &format!("{tag}-target"), "medical", "Germany").await;
    for capability in ["view", "edit"] {
        seed_direct_provider_rule(
            &pool,
            concierge_id,
            admin_id,
            source_provider_id,
            capability,
            "allow",
        )
        .await;
    }
    let source_doctor_id: Uuid = sqlx::query_scalar(
        "INSERT INTO provider_doctors (provider_id, name) VALUES ($1, $2) RETURNING id",
    )
    .bind(source_provider_id)
    .bind(format!("Source doctor {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let target_doctor_id: Uuid = sqlx::query_scalar(
        "INSERT INTO provider_doctors (provider_id, name) VALUES ($1, $2) RETURNING id",
    )
    .bind(target_provider_id)
    .bind(format!("Target doctor {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO provider_doctor_relationships (
                source_doctor_id, target_doctor_id, relationship_type
           ) VALUES ($1, $2, 'professional')"#,
    )
    .bind(source_doctor_id)
    .bind(target_doctor_id)
    .execute(&pool)
    .await
    .unwrap();

    let relationships_path =
        format!("/api/v1/providers/{source_provider_id}/doctors/{source_doctor_id}/relationships");
    let relationship_payload = json!({
        "target_doctor_id": target_doctor_id,
        "target_provider_id": target_provider_id,
        "relationship_type": "referral"
    });

    let (status, relationships) =
        json_request(&app, "GET", &relationships_path, &bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(relationships, json!([]));
    let (status, _) = json_request(
        &app,
        "POST",
        &relationships_path,
        &bearer,
        Some(relationship_payload.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    seed_direct_provider_rule(
        &pool,
        concierge_id,
        admin_id,
        target_provider_id,
        "view",
        "allow",
    )
    .await;
    let (status, relationships) =
        json_request(&app, "GET", &relationships_path, &bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        relationships
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    let (status, _) = json_request(
        &app,
        "POST",
        &relationships_path,
        &bearer,
        Some(relationship_payload.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    seed_direct_provider_rule(
        &pool,
        concierge_id,
        admin_id,
        target_provider_id,
        "use",
        "allow",
    )
    .await;
    let (status, _) = json_request(
        &app,
        "POST",
        &relationships_path,
        &bearer,
        Some(relationship_payload),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn provider_view_deny_overrides_billing_baseline() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-acl-billing-deny");
    let billing_id = seed_staff_user(&pool, &tag, "billing").await;
    let bearer = auth_header_for(billing_id, "billing");
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Germany").await;
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
                user_id, granted_for_role, resource_type, scope_type,
                resource_id, capability, effect, granted_by
           ) VALUES ($1, 'billing', 'provider', 'record', $2, 'view', 'deny', $3)"#,
    )
    .bind(billing_id)
    .bind(provider_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, _) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers?search={tag}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!response_contains_provider(&body, provider_id));
}

#[tokio::test]
async fn provider_edit_deny_blocks_patient_manager_lifecycle_mutations() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-acl-pm-edit-deny");
    let manager_id = seed_staff_user(&pool, &tag, "patient_manager").await;
    let bearer = auth_header_for(manager_id, "patient_manager");
    let provider_id = seed_provider_with_type(&pool, &tag, "non_medical", "Germany").await;
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
                user_id, granted_for_role, resource_type, scope_type,
                resource_id, capability, effect, granted_by
           ) VALUES ($1, 'patient_manager', 'provider', 'record', $2, 'edit', 'deny', $3)"#,
    )
    .bind(manager_id)
    .bind(provider_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    for suffix in ["activate", "deactivate", "delete"] {
        let (status, _) = json_request(
            &app,
            "POST",
            &format!("/api/v1/providers/{provider_id}/{suffix}"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    let still_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM providers WHERE id = $1 AND is_active = true)",
    )
    .bind(provider_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(still_exists);
}

#[tokio::test]
async fn provider_view_does_not_bypass_patient_manager_patient_scope() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-acl-pm-patient-scope");
    let manager_id = seed_staff_user(&pool, &tag, "patient_manager").await;
    let bearer = auth_header_for(manager_id, "patient_manager");
    let provider_id = seed_provider_with_type(&pool, &tag, "medical", "Germany").await;
    let doctor_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO provider_doctors (provider_id, name)
           VALUES ($1, $2)
           RETURNING id"#,
    )
    .bind(provider_id)
    .bind(format!("Scoped doctor {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        r#"INSERT INTO appointments (
                patient_id, provider_id, doctor_id, appointment_type,
                title, date, status, created_by
           ) VALUES (
                $1, $2, $3, 'medical',
                $4, CURRENT_DATE, 'planned', $5
           )"#,
    )
    .bind(patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(format!("Scoped appointment {tag}"))
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, patients) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}/patients"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(patients, json!([]));

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["linked_patients"], json!([]));
    assert_eq!(detail["interactions"], json!([]));

    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
                user_id, granted_for_role, resource_type, scope_type,
                resource_id, capability, effect, granted_by
           ) VALUES ($1, 'patient_manager', 'patient', 'record', $2, 'view', 'allow', $3)"#,
    )
    .bind(manager_id)
    .bind(patient_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, patients) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}/patients"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(patients.as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["id"] == patient_id.to_string())
    }));
}

#[tokio::test]
async fn provider_patient_lists_cap_only_the_patients_the_manager_may_see() {
    let Some((app, pool, admin_id, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-linked-cap");
    let manager_id = seed_staff_user(&pool, &tag, "patient_manager").await;
    let bearer = auth_header_for(manager_id, "patient_manager");
    let provider_id = seed_provider_with_type(&pool, &tag, "medical", "Germany").await;
    let doctor_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO provider_doctors (provider_id, name)
           VALUES ($1, $2)
           RETURNING id"#,
    )
    .bind(provider_id)
    .bind(format!("Busy doctor {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();

    // The manager's own patient was seen a month ago; 205 other patients of the
    // same doctor were seen more recently and fill the 200-row cap on their own.
    let own_patient_id = seed_patient(&pool, admin_id, &tag).await;
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(own_patient_id)
    .bind(manager_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO appointments (
                patient_id, provider_id, doctor_id, appointment_type,
                title, date, status, created_by
           ) VALUES (
                $1, $2, $3, 'medical',
                'Own appointment', CURRENT_DATE - 30, 'planned', $4
           )"#,
    )
    .bind(own_patient_id)
    .bind(provider_id)
    .bind(doctor_id)
    .bind(admin_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"WITH others AS (
               INSERT INTO patients (
                    patient_id, first_name, last_name, birth_date, gender, created_by
               )
               SELECT format('PT-%s-%s', $1::text, n), format('Other %s', n),
                      format('Busy %s', n), DATE '1985-01-01', 'diverse', $2
               FROM generate_series(1, 205) AS n
               RETURNING id
           )
           INSERT INTO appointments (
                patient_id, provider_id, doctor_id, appointment_type,
                title, date, time_start, time_end, status, created_by
           )
           -- Distinct half-hour slots keep the doctor's schedule conflict-free.
           SELECT id, $3, $4, 'medical', 'Busy appointment',
                  CURRENT_DATE - (slot / 20),
                  TIME '07:00' + (slot % 20) * INTERVAL '30 minutes',
                  TIME '07:30' + (slot % 20) * INTERVAL '30 minutes',
                  'planned', $2
           FROM (SELECT id, row_number() OVER (ORDER BY id)::int - 1 AS slot FROM others) numbered"#,
    )
    .bind(&tag)
    .bind(admin_id)
    .bind(provider_id)
    .bind(doctor_id)
    .execute(&pool)
    .await
    .unwrap();

    let own = json!([own_patient_id.to_string()]);
    let ids = |items: &Value, key: &str| {
        json!(
            items
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item[key].clone())
                .collect::<Vec<_>>()
        )
    };

    for path in [
        format!("/api/v1/providers/{provider_id}/patients"),
        format!("/api/v1/providers/{provider_id}/doctors/{doctor_id}/patients"),
    ] {
        let (status, patients) = json_request(&app, "GET", &path, &bearer, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {patients}");
        assert_eq!(ids(&patients, "id"), own, "{path}");
    }

    let (status, detail) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(ids(&detail["linked_patients"], "id"), own);
    assert_eq!(ids(&detail["interactions"], "patient_uuid"), own);
    let doctor = detail["doctors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|doctor| doctor["id"] == doctor_id.to_string())
        .unwrap();
    assert_eq!(ids(&doctor["linked_patients"], "id"), own);
    assert_eq!(doctor["patient_count"], 1);
    assert_eq!(
        doctor["appointment_count"], 0,
        "appointment totals over hidden patients stay redacted"
    );

    let (status, doctor) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}/doctors/{doctor_id}"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{doctor}");
    assert_eq!(ids(&doctor["linked_patients"], "id"), own);
    assert_eq!(ids(&doctor["interactions"], "patient_uuid"), own);
    assert_eq!(doctor["appointment_count"], 0);

    let (status, patients) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers/{provider_id}/patients"),
        &auth_header_for(admin_id, "ceo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(patients.as_array().map(Vec::len), Some(200));
}

#[tokio::test]
async fn insurance_provider_options_include_patient_insurance_names() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-insurance-options");
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let insurance_name = format!("Patient Insurance {tag}");
    sqlx::query("UPDATE patients SET insurance_provider = $2 WHERE id = $1")
        .bind(patient_id)
        .bind(&insurance_name)
        .execute(&pool)
        .await
        .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/providers/insurance-providers?include_inactive=true",
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().expect("insurance providers array");
    assert!(
        items.iter().any(|row| row["name"] == insurance_name),
        "patient insurance provider should be available as a provider/doctor option"
    );
}

#[tokio::test]
async fn providers_list_supports_provider_and_doctor_insurance_filters() {
    let Some((app, pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-insurance-filter");
    let provider_id =
        seed_provider_with_type(&pool, &format!("{tag}-provider"), "medical", "Germany").await;
    let doctor_provider_id = seed_provider_with_type(
        &pool,
        &format!("{tag}-doctor-provider"),
        "medical",
        "Germany",
    )
    .await;
    let decoy_id =
        seed_provider_with_type(&pool, &format!("{tag}-decoy"), "medical", "Germany").await;
    let provider_insurance =
        seed_insurance_provider(&pool, &format!("Provider Insurance {tag}")).await;
    let doctor_insurance = seed_insurance_provider(&pool, &format!("Doctor Insurance {tag}")).await;

    sqlx::query(
        r#"INSERT INTO provider_insurances (provider_id, insurance_provider_id)
           VALUES ($1, $2)"#,
    )
    .bind(provider_id)
    .bind(provider_insurance)
    .execute(&pool)
    .await
    .unwrap();

    let doctor_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO provider_doctors (provider_id, name)
           VALUES ($1, $2)
           RETURNING id"#,
    )
    .bind(doctor_provider_id)
    .bind(format!("Insurance Doctor {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO provider_doctor_insurances (doctor_id, insurance_provider_id)
           VALUES ($1, $2)"#,
    )
    .bind(doctor_id)
    .bind(doctor_insurance)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers?search={tag}&insurance_provider=Provider%20Insurance"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().expect("providers array");
    assert!(items.iter().any(|row| row["id"] == provider_id.to_string()));
    assert!(!items.iter().any(|row| row["id"] == decoy_id.to_string()));
    let row = items
        .iter()
        .find(|row| row["id"] == provider_id.to_string())
        .expect("provider row must be present");
    assert_eq!(
        row["insurance_providers"][0]["name"],
        format!("Provider Insurance {tag}")
    );

    let (status, body) = json_request(
        &app,
        "GET",
        &format!("/api/v1/providers?search={tag}&insurance_provider=Doctor%20Insurance"),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().expect("providers array");
    assert!(
        items
            .iter()
            .any(|row| row["id"] == doctor_provider_id.to_string())
    );
    assert!(!items.iter().any(|row| row["id"] == provider_id.to_string()));
    assert!(!items.iter().any(|row| row["id"] == decoy_id.to_string()));
    let row = items
        .iter()
        .find(|row| row["id"] == doctor_provider_id.to_string())
        .expect("doctor-insured provider row must be present");
    assert_eq!(
        row["doctor_insurance_providers"][0]["name"],
        format!("Doctor Insurance {tag}")
    );
    assert_eq!(
        row["insurance_providers"]
            .as_array()
            .expect("direct provider insurances")
            .len(),
        0,
        "doctor coverage should not be flattened into direct provider insurance"
    );

    let (status, body) = json_request(
        &app,
        "GET",
        &format!(
            "/api/v1/providers?search={tag}&insurance_provider=Provider%20Insurance%2C%20Doctor%20Insurance"
        ),
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().expect("providers array");
    assert!(items.iter().any(|row| row["id"] == provider_id.to_string()));
    assert!(
        items
            .iter()
            .any(|row| row["id"] == doctor_provider_id.to_string())
    );
    assert!(!items.iter().any(|row| row["id"] == decoy_id.to_string()));
}

#[tokio::test]
async fn providers_list_supports_provider_level_fachbereich_city_and_contract_filters() {
    let Some((app, pool, _admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-extra-filters");

    let cardio_id =
        seed_provider_with_type(&pool, &format!("{tag}-cardio"), "medical", "Germany").await;
    let neuro_id =
        seed_provider_with_type(&pool, &format!("{tag}-neuro"), "medical", "Germany").await;
    let _decoy_non_medical =
        seed_provider_with_type(&pool, &format!("{tag}-decoy"), "non_medical", "Germany").await;

    sqlx::query(
        r#"UPDATE providers
           SET fachbereich = $2,
               address_city = $3,
               kooperationsvertrag = $4
           WHERE id = $1"#,
    )
    .bind(cardio_id)
    .bind("Cardiology")
    .bind("Berlin")
    .bind(json!({"valid_from": "2026-01-01"}))
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        r#"UPDATE providers
           SET fachbereich = $2,
               address_city = $3,
               kooperationsvertrag = NULL
           WHERE id = $1"#,
    )
    .bind(neuro_id)
    .bind("Neurology")
    .bind("Munich")
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/providers?fachbereich=Cardiology",
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(
        items.iter().any(|row| row["id"] == cardio_id.to_string()),
        "Cardiology fachbereich filter must include cardio provider"
    );
    assert!(
        !items.iter().any(|row| row["id"] == neuro_id.to_string()),
        "Cardiology fachbereich filter must exclude neuro provider"
    );

    let (status, body) =
        json_request(&app, "GET", "/api/v1/providers?city=Munich", &bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.iter().any(|row| row["id"] == neuro_id.to_string()));
    assert!(!items.iter().any(|row| row["id"] == cardio_id.to_string()));

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/providers?has_contract=true",
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.iter().any(|row| row["id"] == cardio_id.to_string()));
    assert!(!items.iter().any(|row| row["id"] == neuro_id.to_string()));

    let (status, body) = json_request(
        &app,
        "GET",
        "/api/v1/providers?has_contract=false",
        &bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(items.iter().any(|row| row["id"] == neuro_id.to_string()));
    assert!(!items.iter().any(|row| row["id"] == cardio_id.to_string()));
}

#[tokio::test]
async fn providers_list_supports_minimum_rating_filter() {
    let Some((app, pool, admin_id, bearer)) = test_context().await else {
        return;
    };

    let tag = unique_tag("provider-rating-filter");
    let high_rated_id =
        seed_provider_with_type(&pool, &format!("{tag}-high"), "medical", "Germany").await;
    let low_rated_id =
        seed_provider_with_type(&pool, &format!("{tag}-low"), "medical", "Germany").await;
    let patient_a = seed_patient(&pool, admin_id, &format!("{tag}-patient-a")).await;
    let patient_b = seed_patient(&pool, admin_id, &format!("{tag}-patient-b")).await;
    let patient_c = seed_patient(&pool, admin_id, &format!("{tag}-patient-c")).await;

    sqlx::query(
        r#"INSERT INTO patient_feedback_forms (
                patient_id, provider_id, submitted_by, source, overall_score, nps_score
           ) VALUES
                ($1, $2, $3, 'staff_capture', 5, 10),
                ($4, $2, $3, 'staff_capture', 4, 9),
                ($5, $6, $3, 'staff_capture', 3, 6)"#,
    )
    .bind(patient_a)
    .bind(high_rated_id)
    .bind(admin_id)
    .bind(patient_b)
    .bind(patient_c)
    .bind(low_rated_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) =
        json_request(&app, "GET", "/api/v1/providers?rating_gte=4", &bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let items = body.as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|row| row["id"] == high_rated_id.to_string())
    );
    assert!(
        !items
            .iter()
            .any(|row| row["id"] == low_rated_id.to_string())
    );

    let high_rated = items
        .iter()
        .find(|row| row["id"] == high_rated_id.to_string())
        .expect("high-rated provider must stay visible");
    assert_eq!(high_rated["rating_count"], 2);
    let avg_rating = high_rated["avg_rating"]
        .as_f64()
        .expect("avg_rating must be numeric");
    assert!(
        (avg_rating - 4.5).abs() < 0.01,
        "expected avg_rating 4.5, got {avg_rating}"
    );
}

/// QA C-01 (2026-11-12): every role with `providers.view` opens the profile it
/// sees in the list; interpreters read it without prices and interactions.
#[tokio::test]
async fn provider_view_roles_open_the_profile_read_only() {
    let Some((app, pool, _, _)) = test_context().await else {
        return;
    };
    let tag = unique_tag("provider-view-roles");
    let provider_id = seed_provider_with_type(&pool, &tag, "medical", "Germany").await;
    sqlx::query(
        r#"INSERT INTO service_catalog (
                provider_id, service_name, price, currency, valid_from
           ) VALUES ($1, $2, 1234.56, 'EUR', CURRENT_DATE - 30)"#,
    )
    .bind(provider_id)
    .bind(format!("Service {tag}"))
    .execute(&pool)
    .await
    .unwrap();

    for role in ["ceo_assistant", "teamlead_interpreter", "interpreter"] {
        let user_id = seed_staff_user(&pool, &format!("{tag}-{role}"), role).await;
        let bearer = auth_header_for(user_id, role);
        let (status, body) = json_request(
            &app,
            "GET",
            &format!("/api/v1/providers/{provider_id}"),
            &bearer,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{role}: {body}");
        assert_eq!(body["id"], json!(provider_id.to_string()));
        let services = body["services"].as_array().cloned().unwrap_or_default();
        let (services_status, _) = json_request(
            &app,
            "GET",
            &format!("/api/v1/providers/{provider_id}/services"),
            &bearer,
            None,
        )
        .await;
        if role == "ceo_assistant" {
            assert_eq!(services.len(), 1, "{role} reads the price list");
            assert_eq!(services_status, StatusCode::OK);
        } else {
            assert!(services.is_empty(), "{role} must not read prices");
            assert!(body["interactions"].as_array().is_some_and(Vec::is_empty));
            assert_eq!(services_status, StatusCode::FORBIDDEN);
        }
        let (status, _) = json_request(
            &app,
            "POST",
            &format!("/api/v1/providers/{provider_id}/update"),
            &bearer,
            Some(provider_update_payload(
                &format!("Changed {tag}"),
                "medical",
            )),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role} stays read-only");
    }
}
