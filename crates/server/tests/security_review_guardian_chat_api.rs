//! Security review 2026-12-11: a change of a minor's representation ends the
//! former parent's portal access to that child (F-129), and a parent with
//! access to one child sees no chat message, preview, file or export entry
//! that is not tagged with that child (F-017/F-020). Synthetic data only.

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
    selected_patient: Option<Uuid>,
    body: Option<Value>,
) -> (StatusCode, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", auth)
        .header("Content-Type", "application/json");
    if let Some(patient) = selected_patient {
        request = request.header("X-Patient-Id", patient.to_string());
    }
    let request = request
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
        "guardian-chat-{tag}-{}@example.test",
        Uuid::new_v4().simple()
    ))
    .bind(format!("Synthetic {role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_patient(pool: &PgPool, admin: Uuid, tag: &str, suffix: &str, birth: &str) -> Uuid {
    let patient: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by)
           VALUES ($1, 'Synthetic', $2, $3::date, 'diverse', $4)
           RETURNING id"#,
    )
    .bind(format!("GC-{tag}-{suffix}"))
    .bind(format!("Child{suffix}{tag}"))
    .bind(birth)
    .bind(admin)
    .fetch_one(pool)
    .await
    .unwrap();
    support::seed_active_portal_subscription(pool, patient, admin).await;
    patient
}

async fn assign(pool: &PgPool, patient: Uuid, user: Uuid, admin: Uuid, source: &str) {
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by, source)
           VALUES ($1, $2, $3, $4)"#,
    )
    .bind(patient)
    .bind(user)
    .bind(admin)
    .bind(source)
    .execute(pool)
    .await
    .unwrap();
}

async fn active(pool: &PgPool, patient: Uuid, user: Uuid) -> bool {
    sqlx::query_scalar(
        r#"SELECT EXISTS(SELECT 1 FROM patient_assignments
           WHERE patient_id = $1 AND user_id = $2 AND revoked_at IS NULL)"#,
    )
    .bind(patient)
    .bind(user)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A converted request of `child` on which `parent` holds the guardian
/// access of the contact `contact_id`; returns the access id.
async fn seed_converted_lead_access(
    pool: &PgPool,
    admin: Uuid,
    child: Uuid,
    parent: Uuid,
    contact_id: Uuid,
) -> Uuid {
    let lead: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, date_of_birth, created_by,
                              converted_patient_id, qualification_status, trusted_contacts)
           VALUES ('Synthetic', 'Child', CURRENT_DATE - 3650, $1, $2, 'converted',
                   jsonb_build_array(jsonb_build_object(
                       'id', $3::text, 'name', 'Synthetic Mother', 'relation', 'mother')))
           RETURNING id"#,
    )
    .bind(admin)
    .bind(child)
    .bind(contact_id)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query_scalar(
        r#"INSERT INTO lead_portal_access (lead_id, user_id, kind, trusted_contact_id, created_by)
           VALUES ($1, $2, 'guardian', $3, $4) RETURNING id"#,
    )
    .bind(lead)
    .bind(parent)
    .bind(contact_id)
    .bind(admin)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// F-129: deleting or retyping the parent relation of one child ends the
/// parent's portal access to that child in the same change; a relation that
/// stays a parent keeps it, and the sibling keeps its own access.
#[tokio::test]
async fn relation_change_ends_the_former_parents_access_to_that_child_only() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let parent = seed_user(&pool, &tag, "patient").await;
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let own = seed_patient(&pool, admin, &tag, "Own", "1985-01-01").await;
    let first = seed_patient(&pool, admin, &tag, "A", "2016-01-01").await;
    let second = seed_patient(&pool, admin, &tag, "B", "2018-01-01").await;
    assign(&pool, own, parent, admin, "manual").await;
    for child in [first, second] {
        assign(&pool, child, parent, admin, "lead_guardian").await;
        assign(&pool, child, manager, admin, "manual").await;
    }
    // A: the relation names the parent's own record. B: it was converted
    // from the request contact the parent's access belongs to.
    let first_relation: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patient_relations (patient_id, related_patient_id, related_name, relation_type)
           VALUES ($1, $2, 'Synthetic Mother', 'mother') RETURNING id"#,
    )
    .bind(first)
    .bind(own)
    .fetch_one(&pool)
    .await
    .unwrap();
    let contact = Uuid::new_v4();
    let second_access = seed_converted_lead_access(&pool, admin, second, parent, contact).await;
    let second_relation: Uuid = sqlx::query_scalar(
        r#"INSERT INTO patient_relations (patient_id, related_name, relation_type, source_contact_id)
           VALUES ($1, 'Synthetic Mother', 'mother', $2) RETURNING id"#,
    )
    .bind(second)
    .bind(contact)
    .fetch_one(&pool)
    .await
    .unwrap();
    let manager_auth = bearer(manager, "patient_manager");

    // Mother → father: still a parent, the access stays.
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/v1/patients/{first}/relations/{first_relation}/update"),
        &manager_auth,
        None,
        Some(json!({ "related_name": "Synthetic Mother", "relation_type": "father" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(active(&pool, first, parent).await);

    // The relation removed from A: A's access ends, B's stays.
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/v1/patients/{first}/relations/{first_relation}/delete"),
        &manager_auth,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!active(&pool, first, parent).await);
    assert!(active(&pool, second, parent).await);
    assert!(active(&pool, own, parent).await);
    let (reason, manual): (Option<String>, bool) = sqlx::query_as(
        r#"SELECT revoked_reason, manually_revoked_at IS NOT NULL FROM patient_assignments
           WHERE patient_id = $1 AND user_id = $2"#,
    )
    .bind(first)
    .bind(parent)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(reason.as_deref(), Some("custody_changed"));
    assert!(manual);
    let audited: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM audit_log
           WHERE action = 'revoke_guardian_child_access' AND entity_id = $1"#,
    )
    .bind(first)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    // B's relation retyped to a non-representative: B's access and the
    // guardian access on B's converted request end too.
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/v1/patients/{second}/relations/{second_relation}/update"),
        &manager_auth,
        None,
        Some(json!({ "related_name": "Synthetic Mother", "relation_type": "relative" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!active(&pool, second, parent).await);
    assert!(active(&pool, own, parent).await);
    let access_revoked: Option<String> =
        sqlx::query_scalar("SELECT revoked_reason FROM lead_portal_access WHERE id = $1")
            .bind(second_access)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(access_revoked.as_deref(), Some("custody_changed"));
}

/// F-129: staff removing a parent from a repeat request of a known child end
/// that parent's access to the child's record in the same transaction.
#[tokio::test]
async fn removing_a_parent_from_a_repeat_request_ends_the_childs_record_access() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let parent = seed_user(&pool, &tag, "patient").await;
    let child = seed_patient(&pool, admin, &tag, "R", "2017-01-01").await;
    let sibling = seed_patient(&pool, admin, &tag, "S", "2019-01-01").await;
    assign(&pool, child, parent, admin, "lead_guardian").await;
    assign(&pool, sibling, parent, admin, "lead_guardian").await;
    let contact = Uuid::new_v4();
    let lead: Uuid = sqlx::query_scalar(
        r#"INSERT INTO leads (first_name, last_name, date_of_birth, created_by,
                              repeat_patient_id, trusted_contacts)
           VALUES ('Synthetic', 'Repeat', CURRENT_DATE - 3000, $1, $2,
                   jsonb_build_array(jsonb_build_object(
                       'id', $3::text, 'name', 'Synthetic Father', 'relation', 'father')))
           RETURNING id"#,
    )
    .bind(admin)
    .bind(child)
    .bind(contact)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO lead_portal_access (lead_id, user_id, kind, trusted_contact_id, created_by)
           VALUES ($1, $2, 'guardian', $3, $4)"#,
    )
    .bind(lead)
    .bind(parent)
    .bind(contact)
    .bind(admin)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = call(
        &app,
        "DELETE",
        &format!("/api/v1/leads/{lead}/trusted-contacts/{contact}"),
        &bearer(admin, "ceo"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!active(&pool, child, parent).await);
    assert!(active(&pool, sibling, parent).await);
}

/// The legacy messages a parent wrote before the patient tag: the backfill
/// tags them where the login only ever had one record, and leaves the rest.
#[tokio::test]
async fn backfill_tags_only_unambiguous_legacy_messages() {
    let Some((_app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let colleague = seed_user(&pool, &tag, "billing").await;
    let single = seed_user(&pool, &tag, "patient").await;
    let two_children = seed_user(&pool, &tag, "patient").await;
    let one_revoked = seed_user(&pool, &tag, "patient").await;
    let own = seed_patient(&pool, admin, &tag, "O", "1980-01-01").await;
    let first = seed_patient(&pool, admin, &tag, "F", "2015-01-01").await;
    let second = seed_patient(&pool, admin, &tag, "G", "2016-01-01").await;
    assign(&pool, own, single, admin, "manual").await;
    assign(&pool, first, two_children, admin, "lead_guardian").await;
    assign(&pool, second, two_children, admin, "lead_guardian").await;
    assign(&pool, first, one_revoked, admin, "lead_guardian").await;
    assign(&pool, second, one_revoked, admin, "lead_guardian").await;
    sqlx::query(
        "UPDATE patient_assignments SET revoked_at = now() WHERE patient_id = $1 AND user_id = $2",
    )
    .bind(second)
    .bind(one_revoked)
    .execute(&pool)
    .await
    .unwrap();
    let insert = |from: Uuid, to: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO direct_messages (from_user, to_user, message) VALUES ($1, $2, 'Synthetic legacy') RETURNING id",
            )
            .bind(from)
            .bind(to)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let from_single = insert(single, manager).await;
    let to_single = insert(manager, single).await;
    let from_two = insert(two_children, manager).await;
    let from_revoked = insert(one_revoked, manager).await;
    let staff_only = insert(manager, colleague).await;

    support::backfill_legacy_chat_patients(&pool).await;
    support::backfill_legacy_chat_patients(&pool).await;

    let tagged = |id: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Option<Uuid>>(
                "SELECT patient_id FROM direct_messages WHERE id = $1",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(tagged(from_single).await, Some(own));
    assert_eq!(tagged(to_single).await, Some(own));
    assert_eq!(tagged(from_two).await, None);
    assert_eq!(tagged(from_revoked).await, None);
    assert_eq!(tagged(staff_only).await, None);
}

/// F-017/F-020: a parent of two children, in the context of the first, sees
/// only messages tagged with the first child — not the second child's and
/// not the untagged legacy ones — in the history, the list preview, the
/// unread count, the file download and the own Art. 15 export.
#[tokio::test]
async fn guardian_chat_is_bound_to_the_selected_child() {
    let Some((app, pool, admin)) = test_context().await else {
        return;
    };
    let tag = tag();
    let parent = seed_user(&pool, &tag, "patient").await;
    let manager = seed_user(&pool, &tag, "patient_manager").await;
    let first = seed_patient(&pool, admin, &tag, "X", "2015-01-01").await;
    let second = seed_patient(&pool, admin, &tag, "Y", "2017-01-01").await;
    for child in [first, second] {
        assign(&pool, child, parent, admin, "lead_guardian").await;
        assign(&pool, child, manager, admin, "manual").await;
    }
    let untagged_file = format!("{}_legacy.txt", Uuid::new_v4());
    let first_file = format!("{}_first.txt", Uuid::new_v4());
    let message = |from: Uuid,
                   to: Uuid,
                   patient: Option<Uuid>,
                   text: String,
                   file: Option<String>,
                   age: i32| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                r#"INSERT INTO direct_messages (
                       from_user, to_user, patient_id, message, attachment_filename,
                       attachment_mime, attachment_size, attachment_key, created_at
                   ) VALUES ($1, $2, $3, $4, $5, CASE WHEN $5 IS NULL THEN NULL ELSE 'text/plain' END,
                             CASE WHEN $5 IS NULL THEN NULL ELSE 10 END, $6,
                             now() - make_interval(mins => $7))"#,
            )
            .bind(from)
            .bind(to)
            .bind(patient)
            .bind(text)
            .bind(file.as_ref().map(|_| "note.txt"))
            .bind(file)
            .bind(age)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    message(
        manager,
        parent,
        Some(first),
        format!("FIRST-{tag}"),
        Some(first_file.clone()),
        30,
    )
    .await;
    message(
        manager,
        parent,
        Some(second),
        format!("SECOND-{tag}"),
        None,
        20,
    )
    .await;
    // The newest message is the untagged legacy one, with a file.
    message(
        manager,
        parent,
        None,
        format!("LEGACY-{tag}"),
        Some(untagged_file.clone()),
        10,
    )
    .await;

    let parent_auth = bearer(parent, "patient");
    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/messages/{manager}"),
        &parent_auth,
        Some(first),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&format!("FIRST-{tag}")), "{body}");
    assert!(!body.contains(&format!("SECOND-{tag}")), "{body}");
    assert!(!body.contains(&format!("LEGACY-{tag}")), "{body}");

    let (status, body) = call(
        &app,
        "GET",
        "/api/v1/messages/conversations",
        &parent_auth,
        Some(first),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!body.contains(&format!("LEGACY-{tag}")), "{body}");
    assert!(!body.contains(&format!("SECOND-{tag}")), "{body}");

    let (status, body) = call(
        &app,
        "GET",
        "/api/v1/messages/unread-total",
        &parent_auth,
        Some(first),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let unread: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(unread["count"], 1, "{body}");

    // The untagged file is not served; the first child's passes the scope
    // (it exists only in the database, so the disk read reports it missing).
    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/messages/file/{untagged_file}"),
        &parent_auth,
        Some(first),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(!body.contains("document_file_missing"), "{body}");
    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/messages/file/{first_file}"),
        &parent_auth,
        Some(first),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(body.contains("document_file_missing"), "{body}");

    // Staff reading the conversation are bound to the shared children too.
    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/v1/messages/{parent}"),
        &bearer(manager, "patient_manager"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!body.contains(&format!("LEGACY-{tag}")), "{body}");

    let (status, body) = call(
        &app,
        "GET",
        "/api/v1/me/export",
        &parent_auth,
        Some(first),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(&format!("FIRST-{tag}")), "{body}");
    assert!(!body.contains(&format!("SECOND-{tag}")), "{body}");
    assert!(!body.contains(&format!("LEGACY-{tag}")), "{body}");
}
