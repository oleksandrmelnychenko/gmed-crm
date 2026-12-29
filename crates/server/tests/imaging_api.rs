use crate::support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::auth::jwt;

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";
const STUDY_UID: &str = "1.2.826.0.1.3680043.10.1337.100";

pub(crate) fn bearer(user_id: Uuid, role: &str) -> String {
    let token = jwt::issue_access_token(TEST_SECRET, user_id, role, Uuid::new_v4()).unwrap();
    format!("Bearer {token}")
}

pub(crate) async fn seed_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role)
           VALUES ($1, 'test-password-hash', $2, $3)
           RETURNING id"#,
    )
    .bind(format!("{tag}-{role}@example.com"))
    .bind(format!("{role} {tag}"))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

pub(crate) async fn seed_patient(pool: &PgPool, created_by: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender, created_by, languages)
           VALUES ($1, 'Synthetic', $2, '1985-03-04', 'diverse', $3, ARRAY['de']::text[])
           RETURNING id"#,
    )
    .bind(format!("PT-{tag}"))
    .bind(format!("Bild {tag}"))
    .bind(created_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

pub(crate) async fn assign(pool: &PgPool, patient_id: Uuid, user_id: Uuid, by: Uuid) {
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $3)",
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(by)
    .execute(pool)
    .await
    .unwrap();
}

/// A synthetic file with the DICOM marker; the server does not decode images.
fn dicom_bytes(seed: u8) -> Vec<u8> {
    let mut file = vec![0_u8; 128];
    file.extend_from_slice(b"DICM");
    file.extend(std::iter::repeat_n(seed, 64));
    file
}

async fn send(
    app: &axum::Router,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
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
    (status, bytes.to_vec())
}

pub(crate) async fn send_json(
    app: &axum::Router,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (status, bytes) = send(app, method, path, bearer, body).await;
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(null)),
    )
}

async fn upload(
    app: &axum::Router,
    path: &str,
    bearer: &str,
    files: &[(&str, Vec<u8>)],
) -> (StatusCode, Value) {
    let boundary = format!("----gmed-boundary-{}", Uuid::new_v4().simple());
    let items: Vec<Value> = files
        .iter()
        .enumerate()
        .map(|(index, (sop_uid, _))| {
            json!({
                "part": format!("f{index}"),
                "series_uid": format!("{STUDY_UID}.1"),
                "series_number": 1,
                "series_description": "Axial",
                "modality": "CT",
                "sop_uid": sop_uid,
                "instance_number": index + 1,
            })
        })
        .collect();
    let meta = json!({
        "study": { "uid": STUDY_UID, "date": "20261112", "description": "CT Phantom" },
        "items": items,
    });
    let mut body = Vec::new();
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"meta\"\r\n\r\n{meta}\r\n")
            .as_bytes(),
    );
    for (index, (_, bytes)) in files.iter().enumerate() {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"f{index}\"; filename=\"f{index}\"\r\nContent-Type: application/dicom\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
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

#[tokio::test]
async fn imaging_is_stored_once_and_follows_the_clinical_record_access_rules() {
    let Some(ctx) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let (app, pool, admin_id) = (ctx.app, ctx.pool, ctx.admin_id);
    let tag = format!("img-{}", Uuid::new_v4().simple());
    let ceo_id = seed_user(&pool, &tag, "ceo").await;
    let outsider_id = seed_user(&pool, &format!("{tag}-out"), "patient_manager").await;
    let patient_id = seed_patient(&pool, admin_id, &tag).await;
    let ceo = bearer(ceo_id, "ceo");
    let base = format!("/api/v1/patients/{patient_id}/imaging");
    let first = dicom_bytes(7);

    let (status, stored) = upload(
        &app,
        &format!("{base}/upload"),
        &ceo,
        &[
            (&format!("{STUDY_UID}.1.1"), first.clone()),
            (&format!("{STUDY_UID}.1.2"), dicom_bytes(8)),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{stored}");
    assert_eq!(stored["stored"], 2);
    let study_id = stored["study_id"].as_str().unwrap().to_string();

    // Sending the disc again, or resuming a broken upload, stores nothing twice.
    let (status, again) = upload(
        &app,
        &format!("{base}/upload"),
        &ceo,
        &[
            (&format!("{STUDY_UID}.1.2"), dicom_bytes(8)),
            (&format!("{STUDY_UID}.1.3"), dicom_bytes(9)),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(
        (again["stored"].clone(), again["duplicates"].clone()),
        (json!(1), json!(1))
    );

    let (status, refused) = upload(
        &app,
        &format!("{base}/upload"),
        &ceo,
        &[(
            &format!("{STUDY_UID}.1.4"),
            b"MZ this is a program, not an image".to_vec(),
        )],
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"], "imaging_not_dicom");

    let (status, list) = send_json(&app, "GET", &format!("{base}/studies"), &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["count"], 1);
    assert_eq!(list["items"][0]["instance_count"], 3);
    assert_eq!(list["items"][0]["modalities"], json!(["CT"]));
    assert_eq!(list["items"][0]["patient_visible"], false);

    // The list behind the menu item: patients with images, a search finds the others too.
    let other_id = seed_patient(&pool, admin_id, &format!("{tag}-none")).await;
    let ids = |body: &Value| -> Vec<String> {
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_string())
            .collect()
    };
    let (status, all) = send_json(&app, "GET", "/api/v1/imaging/patients", &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert!(!ids(&all).contains(&other_id.to_string()), "{all}");
    let number: String = sqlx::query_scalar("SELECT patient_id FROM patients WHERE id = $1")
        .bind(other_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let (status, found) = send_json(
        &app,
        "GET",
        &format!("/api/v1/imaging/patients?search={number}"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert!(ids(&found).contains(&other_id.to_string()), "{found}");
    let outsider = bearer(outsider_id, "patient_manager");
    let (status, refused) =
        send_json(&app, "GET", "/api/v1/imaging/patients", &outsider, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    let detail_path = format!("{base}/studies/{study_id}");
    let (status, detail) = send_json(&app, "GET", &detail_path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let instance_ids = detail["series"][0]["instance_ids"].as_array().unwrap();
    assert_eq!(instance_ids.len(), 3);
    assert_eq!(detail["series"][0]["frame_counts"], json!([1, 1, 1]));

    // A film: one file, many pictures. An older row is counted when it is opened.
    let mut film = dicom_bytes(0);
    film.extend_from_slice(b"\x28\x00\x08\x00IS\x04\x00120 ");
    let (status, body) = upload(
        &app,
        &format!("{base}/upload"),
        &ceo,
        &[(&format!("{STUDY_UID}.1.7"), film)],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query(
        "UPDATE imaging_instances SET frame_count = NULL WHERE study_id = $1 AND sop_instance_uid LIKE '%.1.7'",
    )
    .bind(Uuid::parse_str(&study_id).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE imaging_series SET modality = 'US' WHERE study_id = $1")
        .bind(Uuid::parse_str(&study_id).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let download = format!("{detail_path}?purpose=download");
    let (status, with_film) = send_json(&app, "GET", &download, &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "{with_film}");
    assert!(
        with_film["series"][0]["frame_counts"]
            .as_array()
            .unwrap()
            .contains(&json!(120)),
        "{with_film}"
    );
    let downloads: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'imaging_study_downloaded' AND entity_id = $1",
    )
    .bind(Uuid::parse_str(&study_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(downloads, 1);
    let file_path = format!(
        "/api/v1/imaging/instances/{}/file",
        instance_ids[0].as_str().unwrap()
    );
    let (status, bytes) = send(&app, "GET", &file_path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        bytes, first,
        "the viewer gets the stored image back unchanged"
    );

    // The files on disk are sealed, never the plain image.
    let storage_key: String =
        sqlx::query_scalar("SELECT storage_key FROM imaging_instances WHERE id = $1")
            .bind(Uuid::parse_str(instance_ids[0].as_str().unwrap()).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    let on_disk = std::fs::read(format!("uploads/documents/imaging/{storage_key}")).unwrap();
    assert!(on_disk.starts_with(b"GMEDENC"), "image file is not sealed");

    // Opening a study is recorded once, with no image text in the record.
    let opened: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'imaging_study_opened' AND entity_id = $1",
    )
    .bind(Uuid::parse_str(&study_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(opened, 1);

    // The images are for the CEO alone: assigned or not, nobody else gets them.
    for role in [
        "patient_manager",
        "ceo_assistant",
        "interpreter",
        "teamlead_interpreter",
        "sales",
        "concierge",
        "billing",
    ] {
        let user_id = seed_user(&pool, &tag, role).await;
        assign(&pool, patient_id, user_id, admin_id).await;
        let token = bearer(user_id, role);
        for path in [
            format!("{base}/studies"),
            detail_path.clone(),
            file_path.clone(),
        ] {
            let (status, _) = send(&app, "GET", &path, &token, None).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{role} GET {path}");
        }
        let (status, _) = upload(
            &app,
            &format!("{base}/upload"),
            &token,
            &[(&format!("{STUDY_UID}.9.1"), dicom_bytes(1))],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role} upload");
        for action in [
            "patient-visibility",
            "delete",
            "trash",
            "restore",
            "compress",
            "decompress",
        ] {
            let (status, _) = send(
                &app,
                "POST",
                &format!("{detail_path}/{action}"),
                &token,
                Some(json!({ "visible": true })),
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{role} {action}");
        }
    }
    let outsider = bearer(outsider_id, "patient_manager");
    for path in [
        format!("{base}/studies"),
        detail_path.clone(),
        file_path.clone(),
    ] {
        let (status, _) = send(&app, "GET", &path, &outsider, None).await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "unassigned manager GET {path}"
        );
    }

    // The patient sees the study only after staff release it.
    let patient_user_id = seed_user(&pool, &tag, "patient").await;
    assign(&pool, patient_id, patient_user_id, admin_id).await;
    let patient = bearer(patient_user_id, "patient");
    let (status, own) = send_json(&app, "GET", "/api/v1/me/imaging/studies", &patient, None).await;
    assert_eq!(status, StatusCode::OK, "{own}");
    assert_eq!(own["count"], 0);
    let (status, _) = send(&app, "GET", &file_path, &patient, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(&app, "GET", &format!("{base}/studies"), &patient, None).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "the staff list is closed to patients"
    );

    let (status, released) = send_json(
        &app,
        "POST",
        &format!("{detail_path}/patient-visibility"),
        &ceo,
        Some(json!({ "visible": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released}");
    let (_, own) = send_json(&app, "GET", "/api/v1/me/imaging/studies", &patient, None).await;
    assert_eq!(own["count"], 1);
    assert!(own["items"][0].get("patient_visible").is_none());
    let (status, bytes) = send(&app, "GET", &file_path, &patient, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, first);

    // Another patient's login never reaches the image, released or not.
    let other_patient_id = seed_patient(&pool, admin_id, &format!("{tag}-b")).await;
    let other_user_id = seed_user(&pool, &format!("{tag}-b"), "patient").await;
    assign(&pool, other_patient_id, other_user_id, admin_id).await;
    let (status, _) = send(
        &app,
        "GET",
        &file_path,
        &bearer(other_user_id, "patient"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Packing the files saves space and changes nothing the viewer gets.
    let disk_path = format!("uploads/documents/imaging/{storage_key}");
    let size_before = std::fs::metadata(&disk_path).unwrap().len();
    sqlx::query("UPDATE imaging_studies SET compression_state = 'running' WHERE id = $1")
        .bind(Uuid::parse_str(&study_id).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = send(
        &app,
        "POST",
        &format!("{detail_path}/delete"),
        &ceo,
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "no delete under a packing run"
    );
    sqlx::query("UPDATE imaging_studies SET compression_state = NULL WHERE id = $1")
        .bind(Uuid::parse_str(&study_id).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    // A file that cannot be read keeps its place: packing leaves it alone and the
    // study stays open for another run.
    let (broken_id, broken_key): (Uuid, String) = sqlx::query_as(
        "SELECT id, storage_key FROM imaging_instances WHERE study_id = $1 AND storage_key <> $2 LIMIT 1",
    )
    .bind(Uuid::parse_str(&study_id).unwrap())
    .bind(&storage_key)
    .fetch_one(&pool)
    .await
    .unwrap();
    let broken_path = format!("uploads/documents/imaging/{broken_key}");
    let intact = std::fs::read(&broken_path).unwrap();
    std::fs::write(&broken_path, &intact[..intact.len() / 2]).unwrap();
    let (status, _) = send(
        &app,
        "POST",
        &format!("{detail_path}/compress"),
        &ceo,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    support::wait_until("the first packing run ends", || {
        let pool = pool.clone();
        let study_id = Uuid::parse_str(&study_id).unwrap();
        async move {
            sqlx::query_scalar::<_, bool>(
                "SELECT compression_state IS NULL AND compressed_at IS NOT NULL FROM imaging_studies WHERE id = $1",
            )
            .bind(study_id)
            .fetch_one(&pool)
            .await
            .unwrap_or(false)
        }
    })
    .await;
    assert_eq!(
        std::fs::read(&broken_path).unwrap().len(),
        intact.len() / 2,
        "a file that failed to pack is left as it was"
    );
    let untouched: Option<i64> =
        sqlx::query_scalar("SELECT stored_size FROM imaging_instances WHERE id = $1")
            .bind(broken_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(untouched, None);
    std::fs::write(&broken_path, &intact).unwrap();

    let (status, started) = send_json(
        &app,
        "POST",
        &format!("{detail_path}/compress"),
        &ceo,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    support::wait_until("the study is packed", || {
        let pool = pool.clone();
        let study_id = Uuid::parse_str(&study_id).unwrap();
        async move {
            sqlx::query_scalar::<_, bool>(
                "SELECT compression_state = 'done' FROM imaging_studies WHERE id = $1",
            )
            .bind(study_id)
            .fetch_one(&pool)
            .await
            .unwrap_or(false)
        }
    })
    .await;
    let size_after = std::fs::metadata(&disk_path).unwrap().len();
    assert!(
        size_after < size_before,
        "packed file is smaller: {size_after} < {size_before}"
    );
    assert!(
        std::fs::read(&disk_path).unwrap().starts_with(b"GMEDENC"),
        "packed file stays sealed"
    );
    let (total, stored): (i64, i64) =
        sqlx::query_as("SELECT total_bytes, stored_bytes FROM imaging_studies WHERE id = $1")
            .bind(Uuid::parse_str(&study_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(stored < total, "{stored} < {total}");
    let (status, bytes) = send(&app, "GET", &file_path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, first, "a packed image comes back unchanged");
    // In the archive the study shows its weight and is not opened until unpacked.
    let (status, refused) = send_json(&app, "GET", &detail_path, &ceo, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"], "imaging_study_archived");
    let (status, refused) = send_json(
        &app,
        "GET",
        &format!("/api/v1/me/imaging/studies/{study_id}"),
        &patient,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    let (_, own) = send_json(&app, "GET", "/api/v1/me/imaging/studies", &patient, None).await;
    assert_eq!(own["items"][0]["archived"], true);
    let (status, _) = send(
        &app,
        "POST",
        &format!("{detail_path}/decompress"),
        &ceo,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    support::wait_until("the study is unpacked", || {
        let pool = pool.clone();
        let study_id = Uuid::parse_str(&study_id).unwrap();
        async move {
            sqlx::query_scalar::<_, bool>(
                "SELECT compression_state IS NULL AND stored_bytes IS NULL FROM imaging_studies WHERE id = $1",
            )
            .bind(study_id)
            .fetch_one(&pool)
            .await
            .unwrap_or(false)
        }
    })
    .await;
    assert_eq!(
        std::fs::metadata(&disk_path).unwrap().len(),
        size_before,
        "unpacked file is as large as before"
    );
    let (status, bytes) = send(&app, "GET", &file_path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, first, "an unpacked image is the original");
    let (status, _) = send(&app, "GET", &detail_path, &ceo, None).await;
    assert_eq!(status, StatusCode::OK, "an unpacked study opens again");

    // In the trash the study is hidden from everybody, its files stay; it can be put back.
    let (status, trashed) = send_json(
        &app,
        "POST",
        &format!("{detail_path}/trash"),
        &ceo,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{trashed}");
    assert!(std::path::Path::new(&disk_path).exists());
    let (_, kept) = send_json(&app, "GET", &format!("{base}/studies"), &ceo, None).await;
    assert_eq!(kept["count"], 0);
    let (_, in_trash) = send_json(
        &app,
        "GET",
        &format!("{base}/studies?trash=true"),
        &ceo,
        None,
    )
    .await;
    assert_eq!(in_trash["count"], 1);
    assert!(in_trash["items"][0]["deleted_at"].is_string());
    let (_, own) = send_json(&app, "GET", "/api/v1/me/imaging/studies", &patient, None).await;
    assert_eq!(
        own["count"], 0,
        "the patient no longer sees a trashed study"
    );
    for (who, token) in [("ceo", &ceo), ("patient", &patient)] {
        let (status, _) = send(&app, "GET", &file_path, token, None).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "{who} image of a trashed study"
        );
    }
    let (status, _) = send(&app, "GET", &detail_path, &ceo, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "GET",
        &format!("/api/v1/me/imaging/studies/{study_id}"),
        &patient,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, restored) = send_json(
        &app,
        "POST",
        &format!("{detail_path}/restore"),
        &ceo,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    let (_, own) = send_json(&app, "GET", "/api/v1/me/imaging/studies", &patient, None).await;
    assert_eq!(own["count"], 1);
    let (status, bytes) = send(&app, "GET", &file_path, &patient, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, first);
    let trash_events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE entity_id = $1 AND action IN ('imaging_study_trashed', 'imaging_study_restored', 'imaging_study_compressed', 'imaging_study_decompressed')",
    )
    .bind(Uuid::parse_str(&study_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        trash_events, 5,
        "two packing runs, unpacking, trash, restore"
    );

    // Deleting the study removes its files from disk.
    let (status, deleted) = send_json(
        &app,
        "POST",
        &format!("{detail_path}/delete"),
        &ceo,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert!(!std::path::Path::new(&format!("uploads/documents/imaging/{storage_key}")).exists());
    let (status, _) = send(&app, "GET", &file_path, &ceo, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The viewer's image requests are not written to the audit log one by one. The rows
    // are written in the background, so wait for the later delete request first.
    support::wait_until("http audit row of the study delete", || {
        let pool = pool.clone();
        async move {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM audit_log
                 WHERE action = 'http_request' AND user_id = $1
                   AND context->>'route' LIKE '%/imaging/studies/%/delete'",
            )
            .bind(ceo_id)
            .fetch_one(&pool)
            .await
            .unwrap();
            count >= 1
        }
    })
    .await;
    let image_reads: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log
         WHERE action = 'http_request' AND (context->>'status')::int < 400
           AND user_id = ANY($1) AND context->>'route' LIKE '%/imaging/instances/%'",
    )
    .bind(vec![ceo_id, patient_user_id])
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(image_reads, 0, "each viewed image wrote an audit row");

    // The patient uploads the same examination: it is kept as the patient's own study.
    let (status, own_upload) = upload(
        &app,
        "/api/v1/me/imaging/upload",
        &patient,
        &[
            (&format!("{STUDY_UID}.1.1"), first.clone()),
            (&format!("{STUDY_UID}.1.2"), dicom_bytes(8)),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{own_upload}");
    assert_eq!(own_upload["stored"], 2);
    let own_study_id = own_upload["study_id"].as_str().unwrap().to_string();
    let (_, own) = send_json(&app, "GET", "/api/v1/me/imaging/studies", &patient, None).await;
    assert_eq!(own["count"], 1);
    assert_eq!(own["items"][0]["uploaded_by_patient"], true);
    let (status, own_detail) = send_json(
        &app,
        "GET",
        &format!("/api/v1/me/imaging/studies/{own_study_id}"),
        &patient,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{own_detail}");
    assert_eq!(
        own_detail["series"][0]["instance_ids"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Staff upload it again: a separate study the patient does not see until released.
    let (status, staff_again) = upload(
        &app,
        &format!("{base}/upload"),
        &ceo,
        &[(&format!("{STUDY_UID}.1.7"), dicom_bytes(3))],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{staff_again}");
    assert_eq!(staff_again["stored"], 1);
    let staff_study_id = staff_again["study_id"].as_str().unwrap().to_string();
    assert_ne!(staff_study_id, own_study_id);
    let (_, list) = send_json(&app, "GET", &format!("{base}/studies"), &ceo, None).await;
    assert_eq!(list["count"], 2);
    let (_, own) = send_json(&app, "GET", "/api/v1/me/imaging/studies", &patient, None).await;
    assert_eq!(
        own["count"], 1,
        "a staff upload opened itself to the patient"
    );
    let (status, _) = send(
        &app,
        "GET",
        &format!("/api/v1/me/imaging/studies/{staff_study_id}"),
        &patient,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The patient's cabinet has no release or delete action on the staff routes.
    for action in [
        "patient-visibility",
        "delete",
        "trash",
        "restore",
        "compress",
        "decompress",
    ] {
        let (status, _) = send(
            &app,
            "POST",
            &format!("{base}/studies/{staff_study_id}/{action}"),
            &patient,
            Some(json!({ "visible": true })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "patient {action}");
    }
}
