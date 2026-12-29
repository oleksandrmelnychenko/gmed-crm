//! Medical imaging (CT, MRI, X-ray) kept with the patient.
//!
//! One examination is hundreds of small DICOM files. The browser unpacks the disc or
//! archive and sends the images in batches; each image is stored as its own sealed file
//! and grouped as study -> series -> image. The viewer then loads single images.
//!
//! Among staff the CEO alone opens, uploads, releases or deletes images. A patient sees a study once it is released
//! to them, or when they uploaded it themselves.
//!
//! A study can be put into the trash (hidden everywhere, files kept, can be put back) or
//! deleted for good. Its files can be packed without loss to save disk space; a packed
//! file is unpacked on every read, so the viewer never sees the difference.

use std::{
    collections::{HashMap, HashSet},
    path::{Path as FsPath, PathBuf},
};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Extension, Multipart, Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use gmed_domain::{access::capabilities::Capability, role::Role};

use crate::{
    audit::{self, AuditContext},
    auth::middleware::AuthUser,
    file_scan::{self, FileScanOutcome},
    routes::{
        documents::{MAX_FILE_SIZE, open_document_bytes, seal_document_bytes},
        me::resolve_self_patient_id,
        patients::{ensure_patient_processing_allows, has_patient_access, has_patient_edit_access},
    },
    state::AppState,
};

/// Inside the documents directory on purpose: the key-rotation sweeper and the
/// sealed-file checks walk that tree, so image files are covered without extra wiring.
const IMAGING_DIR: &str = "uploads/documents/imaging";
const MAX_BATCH_FILES: usize = 600;
const MAX_STUDY_INSTANCES: i64 = 20_000;
/// Images share the disk with everything else until they get a volume of their own;
/// past this total new uploads are refused instead of filling the disk.
const DEFAULT_STORAGE_LIMIT_GB: i64 = 100;
/// No film is longer; a larger number is a damaged or made-up file.
const MAX_FRAMES: i32 = 20_000;
const FRAME_COUNT_PARALLEL: usize = 8;
const DICOM_MAGIC_OFFSET: usize = 128;
const AUDIT_ENTITY: &str = "clinical_record";
/// Marks a packed image file (inside the seal). A DICOM file starts with a 128-byte
/// preamble, so the marker also has to be absent from position 128 on to be trusted.
const PACKED_MAGIC: &[u8; 8] = b"GMEDZST1";
const PACKING_EXTENSION: &str = "packing";
const PACK_LEVEL: i32 = 19;
const PACK_PARALLEL: usize = 4;
/// Packing that saves less than this share is not worth an unpack on every read.
const PACK_MIN_SAVING_PERCENT: usize = 5;

pub fn router() -> Router<AppState> {
    let uploads = Router::new()
        .route("/patients/{patient_id}/imaging/upload", post(upload_staff))
        .route("/me/imaging/upload", post(upload_portal))
        .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024));

    Router::new()
        .merge(uploads)
        .route("/patients/{patient_id}/imaging/studies", get(list_staff))
        .route(
            "/patients/{patient_id}/imaging/studies/{study_id}",
            get(detail_staff),
        )
        .route(
            "/patients/{patient_id}/imaging/studies/{study_id}/patient-visibility",
            post(set_patient_visibility),
        )
        .route(
            "/patients/{patient_id}/imaging/studies/{study_id}/trash",
            post(trash_study),
        )
        .route(
            "/patients/{patient_id}/imaging/studies/{study_id}/restore",
            post(restore_study),
        )
        .route(
            "/patients/{patient_id}/imaging/studies/{study_id}/delete",
            post(delete_study),
        )
        .route(
            "/patients/{patient_id}/imaging/studies/{study_id}/compress",
            post(compress_study),
        )
        .route(
            "/patients/{patient_id}/imaging/studies/{study_id}/decompress",
            post(decompress_study),
        )
        .route("/imaging/patients", get(list_imaging_patients))
        .route("/me/imaging/studies", get(list_portal))
        .route("/me/imaging/studies/{study_id}", get(detail_portal))
        .route("/imaging/instances/{instance_id}/file", get(instance_file))
}

fn err(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("Error"),
            "message": message,
        })),
    )
        .into_response()
}

fn coded(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": code, "message": message }))).into_response()
}

fn internal(error: impl std::fmt::Display, context: &'static str) -> Response {
    tracing::error!(%error, "{context}");
    err(StatusCode::INTERNAL_SERVER_ERROR, "Imaging request failed")
}

/// Medical images are for the CEO alone (owner 2026-12-23), and for the patient in
/// the own cabinet.
async fn require_staff_read(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), Response> {
    auth.require_exact_role(&[Role::Ceo])?;
    if !has_patient_access(state, auth, patient_id).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
}

async fn require_staff_write(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), Response> {
    auth.require_exact_role(&[Role::Ceo])?;
    auth.require_capability(Capability::PatientsMedicalEdit)?;
    if !has_patient_edit_access(state, auth, patient_id).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Storage
// ---------------------------------------------------------------------------

/// A storage key is `<study uuid>/<image uuid>`; anything else never reaches the disk.
fn imaging_path(storage_key: &str) -> Option<PathBuf> {
    let (study, image) = storage_key.split_once('/')?;
    let study = Uuid::parse_str(study).ok()?;
    let image = Uuid::parse_str(image).ok()?;
    Some(
        FsPath::new(IMAGING_DIR)
            .join(study.to_string())
            .join(image.to_string()),
    )
}

fn write_private(path: &FsPath, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    Ok(())
}

fn is_packed(bytes: &[u8]) -> bool {
    bytes.starts_with(PACKED_MAGIC) && !is_dicom_file(bytes)
}

/// The image as it was uploaded, whether its file is packed or not.
fn unpack_image(bytes: Vec<u8>) -> Result<Vec<u8>, std::io::Error> {
    if !is_packed(&bytes) {
        return Ok(bytes);
    }
    zstd::bulk::decompress(&bytes[PACKED_MAGIC.len()..], MAX_FILE_SIZE + 1024 * 1024)
}

/// Reads one stored image: opens the seal and unpacks it.
fn read_image(path: &FsPath) -> Result<Vec<u8>, std::io::Error> {
    unpack_image(open_document_bytes(std::fs::read(path)?)?)
}

/// Packs one stored image in place and returns what it now takes on disk (before the
/// seal). The new file replaces the old one in a single rename, so a reader always finds
/// a whole file; a file that hardly shrinks is left as it is.
fn pack_image_file(path: &FsPath) -> Result<i64, String> {
    let plain = open_document_bytes(std::fs::read(path).map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())?;
    if is_packed(&plain) {
        return Ok(plain.len() as i64);
    }
    let mut packed = PACKED_MAGIC.to_vec();
    packed.extend(zstd::bulk::compress(&plain, PACK_LEVEL).map_err(|error| error.to_string())?);
    if packed.len() * 100 > plain.len() * (100 - PACK_MIN_SAVING_PERCENT) {
        return Ok(plain.len() as i64);
    }
    // Never replace the original by something that does not give it back.
    if unpack_image(packed.clone()).map_err(|error| error.to_string())? != plain {
        return Err("packed image does not unpack to the original".to_string());
    }
    let sealed = seal_document_bytes(&packed)?;
    let temporary = path.with_extension(PACKING_EXTENSION);
    let _ = std::fs::remove_file(&temporary);
    write_private(&temporary, &sealed).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, path).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        error.to_string()
    })?;
    Ok(packed.len() as i64)
}

/// Puts one packed image back as it was uploaded, in place.
fn unpack_image_file(path: &FsPath) -> Result<(), String> {
    let stored = open_document_bytes(std::fs::read(path).map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())?;
    if !is_packed(&stored) {
        return Ok(());
    }
    let plain = unpack_image(stored).map_err(|error| error.to_string())?;
    let sealed = seal_document_bytes(&plain)?;
    let temporary = path.with_extension(PACKING_EXTENSION);
    let _ = std::fs::remove_file(&temporary);
    write_private(&temporary, &sealed).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, path).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        error.to_string()
    })
}

/// Removes image files after their rows are gone, then the emptied study folders.
pub(crate) async fn remove_imaging_blobs(storage_keys: &[String]) {
    let mut folders = HashSet::new();
    for key in storage_keys {
        let Some(path) = imaging_path(key) else {
            tracing::warn!("refusing to remove unsafe imaging storage key");
            continue;
        };
        if let Err(error) = tokio::fs::remove_file(&path).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, path = %path.display(), "remove imaging file");
        }
        // What a packing run cut short may have left next to it.
        let _ = tokio::fs::remove_file(path.with_extension(PACKING_EXTENSION)).await;
        if let Some(folder) = path.parent() {
            folders.insert(folder.to_path_buf());
        }
    }
    for folder in folders {
        // Fails while another image of the study is still there, which is intended.
        let _ = tokio::fs::remove_dir(&folder).await;
    }
}

/// Deletes every study of the patient inside the caller's transaction and returns the
/// files to remove after commit (erasure of a patient record, purge of a prospect).
pub(crate) async fn delete_patient_imaging_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    let keys: Vec<String> = sqlx::query_scalar(
        r#"SELECT i.storage_key
           FROM imaging_instances i
           JOIN imaging_studies s ON s.id = i.study_id
           WHERE s.patient_id = $1"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM imaging_studies WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut **tx)
        .await?;
    Ok(keys)
}

/// What is held about the patient's imaging, for the data export (Art. 15): the studies
/// and their size. The image files themselves are handed over on request.
pub(crate) async fn export_patient_imaging(
    pool: &sqlx::PgPool,
    patient_id: Uuid,
) -> Result<Value, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT study_date, description, institution, source, patient_visible,
                  instance_count, total_bytes, created_at, deleted_at IS NOT NULL AS in_trash
           FROM imaging_studies
           WHERE patient_id = $1
           ORDER BY created_at"#,
    )
    .bind(patient_id)
    .fetch_all(pool)
    .await?;
    Ok(Value::Array(
        rows.iter()
            .map(|row| {
                json!({
                    "study_date": row.get::<Option<NaiveDate>, _>("study_date"),
                    "description": row.get::<Option<String>, _>("description"),
                    "institution": row.get::<Option<String>, _>("institution"),
                    "uploaded_by": row.get::<String, _>("source"),
                    "visible_to_patient": row.get::<bool, _>("patient_visible"),
                    "in_trash": row.get::<bool, _>("in_trash"),
                    "image_count": row.get::<i32, _>("instance_count"),
                    "total_bytes": row.get::<i64, _>("total_bytes"),
                    "stored_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
                })
            })
            .collect(),
    ))
}

// ---------------------------------------------------------------------------
// Upload
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct UploadMeta {
    study: StudyMeta,
    items: Vec<ItemMeta>,
}

#[derive(Deserialize)]
struct StudyMeta {
    uid: String,
    date: Option<String>,
    description: Option<String>,
    institution: Option<String>,
}

#[derive(Deserialize)]
struct ItemMeta {
    part: String,
    series_uid: String,
    series_number: Option<i32>,
    series_description: Option<String>,
    modality: Option<String>,
    body_part: Option<String>,
    sop_uid: String,
    instance_number: Option<i32>,
}

fn valid_uid(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64 && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

fn clean_text(value: Option<&str>, max_chars: usize) -> Option<String> {
    let cleaned: String = value?
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(max_chars)
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// DICOM dates are `YYYYMMDD`; the browser may also send an ISO date.
fn parse_study_date(value: Option<&str>) -> Option<NaiveDate> {
    let value = value?.trim();
    NaiveDate::parse_from_str(value, "%Y%m%d")
        .or_else(|_| NaiveDate::parse_from_str(value, "%Y-%m-%d"))
        .ok()
}

fn is_dicom_file(bytes: &[u8]) -> bool {
    bytes.get(DICOM_MAGIC_OFFSET..DICOM_MAGIC_OFFSET + 4) == Some(b"DICM".as_slice())
}

/// How many pictures the file holds: `Number of Frames` (0028,0008) from its header.
fn frame_count(bytes: &[u8]) -> i32 {
    const FRAMES: [u8; 4] = [0x28, 0x00, 0x08, 0x00];
    const PIXELS: [u8; 4] = [0xE0, 0x7F, 0x10, 0x00];
    let Some(data) = bytes.get(DICOM_MAGIC_OFFSET + 4..) else {
        return 1;
    };
    for (at, tag) in data.windows(4).enumerate() {
        if tag == PIXELS {
            break;
        }
        if tag != FRAMES {
            continue;
        }
        let Some(head) = data.get(at + 4..at + 8) else {
            break;
        };
        // "IS" and a short length, or a long length where the file names no types.
        let length = if &head[..2] == b"IS" {
            usize::from(u16::from_le_bytes([head[2], head[3]]))
        } else {
            u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize
        };
        if length > 12 {
            continue;
        }
        let frames = data
            .get(at + 8..at + 8 + length)
            .and_then(|value| std::str::from_utf8(value).ok())
            .and_then(|value| value.trim_matches([' ', '\0']).parse::<i32>().ok());
        if let Some(frames) = frames.filter(|frames| *frames > 0) {
            let possible = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
            return frames.min(MAX_FRAMES).min(possible);
        }
    }
    1
}

/// Counts the pictures of files stored before that was done: of one study when it is
/// opened, of all of them once after the update. An unreadable file stays uncounted.
async fn count_missing_frames(
    pool: &sqlx::PgPool,
    study_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let missing: Vec<(Uuid, String)> = sqlx::query_as(
        r#"SELECT id, storage_key FROM imaging_instances
           WHERE frame_count IS NULL AND ($1::uuid IS NULL OR study_id = $1)
           ORDER BY study_id, id"#,
    )
    .bind(study_id)
    .fetch_all(pool)
    .await?;
    for chunk in missing.chunks(FRAME_COUNT_PARALLEL) {
        let mut readers = tokio::task::JoinSet::new();
        for (id, storage_key) in chunk.iter().cloned() {
            readers.spawn_blocking(move || {
                let bytes = read_image(&imaging_path(&storage_key)?).ok()?;
                Some((id, frame_count(&bytes)))
            });
        }
        let (mut ids, mut frames) = (Vec::new(), Vec::new());
        while let Some(read) = readers.join_next().await {
            if let Ok(Some((id, count))) = read {
                ids.push(id);
                frames.push(count);
            }
        }
        sqlx::query(
            r#"UPDATE imaging_instances i SET frame_count = counted.frames
               FROM UNNEST($1::uuid[], $2::int[]) AS counted(id, frames)
               WHERE i.id = counted.id"#,
        )
        .bind(&ids)
        .bind(&frames)
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub fn spawn_frame_count(state: AppState) {
    tokio::spawn(async move {
        // A packing run cut short by a restart: the study can be packed again, the
        // files already done are skipped.
        if let Err(error) = sqlx::query(
            r#"UPDATE imaging_studies
               SET compression_state = CASE WHEN compression_state = 'unpacking' THEN 'done' END
               WHERE compression_state IN ('running', 'unpacking')"#,
        )
        .execute(&state.db)
        .await
        {
            tracing::warn!(%error, "reset interrupted imaging packing");
        }
        if let Err(error) = count_missing_frames(&state.db, None).await {
            tracing::warn!(%error, "count the frames of stored images");
        }
    });
}

fn storage_limit_bytes() -> i64 {
    std::env::var("GMED_IMAGING_STORAGE_LIMIT_GB")
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|gb| *gb > 0)
        .unwrap_or(DEFAULT_STORAGE_LIMIT_GB)
        .saturating_mul(1024 * 1024 * 1024)
}

struct IncomingImage {
    meta: ItemMeta,
    bytes: axum::body::Bytes,
}

async fn read_upload(
    mut multipart: Multipart,
) -> Result<(StudyMeta, Vec<IncomingImage>), Response> {
    let mut meta: Option<UploadMeta> = None;
    let mut parts: HashMap<String, axum::body::Bytes> = HashMap::new();
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(error) => {
                return Err(crate::file_sniff::upload_read_failure(
                    &error,
                    MAX_FILE_SIZE,
                ));
            }
        };
        let name = field.name().unwrap_or_default().to_string();
        let bytes = field
            .bytes()
            .await
            .map_err(|error| crate::file_sniff::upload_read_failure(&error, MAX_FILE_SIZE))?;
        if name == "meta" {
            meta = Some(
                serde_json::from_slice(&bytes)
                    .map_err(|_| err(StatusCode::BAD_REQUEST, "Invalid upload description"))?,
            );
        } else {
            if parts.len() >= MAX_BATCH_FILES {
                return Err(err(
                    StatusCode::BAD_REQUEST,
                    "Too many images in one request",
                ));
            }
            parts.insert(name, bytes);
        }
    }
    let meta = meta.ok_or_else(|| err(StatusCode::BAD_REQUEST, "Upload description is missing"))?;
    if !valid_uid(&meta.study.uid) {
        return Err(err(StatusCode::BAD_REQUEST, "Invalid study identifier"));
    }
    if meta.items.is_empty() || meta.items.len() != parts.len() {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "Images do not match the upload description",
        ));
    }
    let mut seen = HashSet::new();
    let mut images = Vec::with_capacity(meta.items.len());
    for item in meta.items {
        if !valid_uid(&item.series_uid) || !valid_uid(&item.sop_uid) {
            return Err(err(StatusCode::BAD_REQUEST, "Invalid image identifier"));
        }
        if !seen.insert(item.sop_uid.clone()) {
            return Err(err(
                StatusCode::BAD_REQUEST,
                "The same image was sent twice",
            ));
        }
        let bytes = parts.remove(&item.part).ok_or_else(|| {
            err(
                StatusCode::BAD_REQUEST,
                "Images do not match the upload description",
            )
        })?;
        if bytes.len() > MAX_FILE_SIZE {
            return Err(crate::file_sniff::upload_too_large(MAX_FILE_SIZE));
        }
        if !is_dicom_file(&bytes) {
            return Err(coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "imaging_not_dicom",
                "The file is not a DICOM image",
            ));
        }
        images.push(IncomingImage { meta: item, bytes });
    }
    Ok((meta.study, images))
}

async fn store_batch(
    state: &AppState,
    auth: &AuthUser,
    audit_ctx: &AuditContext,
    patient_id: Uuid,
    source: &'static str,
    multipart: Multipart,
) -> Result<Json<Value>, Response> {
    ensure_patient_processing_allows(state, patient_id, "storing medical images").await?;
    let (study, images) = read_upload(multipart).await?;
    let batch_bytes: i64 = images.iter().map(|image| image.bytes.len() as i64).sum();

    let stored_total: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(COALESCE(stored_bytes, total_bytes)), 0)::BIGINT FROM imaging_studies",
    )
    .fetch_one(&state.db)
    .await
    .map_err(|error| internal(error, "sum imaging storage"))?;
    if stored_total.saturating_add(batch_bytes) > storage_limit_bytes() {
        return Err(coded(
            StatusCode::INSUFFICIENT_STORAGE,
            "imaging_storage_full",
            "Image storage is full",
        ));
    }

    match file_scan::scan_upload_batch(images.iter().map(|image| image.bytes.to_vec()).collect())
        .await
    {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!("imaging upload stored without a malware scan (scanner disabled)");
        }
        Err(message) => {
            tracing::warn!(error = %message, "imaging upload refused by the malware scan");
            return Err(crate::file_sniff::upload_refusal(&message));
        }
    }

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| internal(error, "begin imaging upload"))?;

    // Sending a study that lies in the trash again takes it out of the trash.
    let restored: Option<Uuid> = sqlx::query_scalar(
        r#"UPDATE imaging_studies SET deleted_at = NULL, deleted_by = NULL, updated_at = now()
           WHERE patient_id = $1 AND study_instance_uid = $2 AND source = $3
             AND deleted_at IS NOT NULL
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(&study.uid)
    .bind(source)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| internal(error, "restore imaging study"))?;
    if let Some(restored_id) = restored {
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "imaging_study_restored",
                Some(auth.user_id),
                AUDIT_ENTITY,
                Some(restored_id),
                json!({ "patient_id": patient_id, "by_upload": true }),
            ),
        )
        .await
        .map_err(|error| internal(error, "audit imaging restore"))?;
    }

    // The same examination from staff and from the patient stays two studies: a patient
    // upload never opens what staff have not released.
    let study_row = sqlx::query(
        r#"INSERT INTO imaging_studies
               (patient_id, study_instance_uid, study_date, description, institution,
                source, uploaded_by, patient_visible)
           VALUES ($1, $2, $3, $4, $5, $6, $7, FALSE)
           ON CONFLICT (patient_id, study_instance_uid, source) DO UPDATE
           SET updated_at = now(),
               study_date = COALESCE(imaging_studies.study_date, EXCLUDED.study_date),
               description = COALESCE(imaging_studies.description, EXCLUDED.description),
               institution = COALESCE(imaging_studies.institution, EXCLUDED.institution)
           RETURNING id, (xmax = 0) AS inserted, instance_count"#,
    )
    .bind(patient_id)
    .bind(&study.uid)
    .bind(parse_study_date(study.date.as_deref()))
    .bind(clean_text(study.description.as_deref(), 200))
    .bind(clean_text(study.institution.as_deref(), 200))
    .bind(source)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| internal(error, "upsert imaging study"))?;
    let study_id: Uuid = study_row.get("id");
    let study_created: bool = study_row.get("inserted");
    let existing_count = i64::from(study_row.get::<i32, _>("instance_count"));

    let sop_uids: Vec<String> = images
        .iter()
        .map(|image| image.meta.sop_uid.clone())
        .collect();
    let already_stored: HashSet<String> = sqlx::query_scalar::<_, String>(
        "SELECT sop_instance_uid FROM imaging_instances WHERE study_id = $1 AND sop_instance_uid = ANY($2)",
    )
    .bind(study_id)
    .bind(&sop_uids)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| internal(error, "load stored imaging instances"))?
    .into_iter()
    .collect();
    let fresh: Vec<IncomingImage> = images
        .into_iter()
        .filter(|image| !already_stored.contains(&image.meta.sop_uid))
        .collect();
    let duplicates = sop_uids.len() - fresh.len();
    if existing_count + fresh.len() as i64 > MAX_STUDY_INSTANCES {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "imaging_study_too_large",
            "The study has too many images",
        ));
    }

    let mut series_ids: HashMap<String, Uuid> = HashMap::new();
    for image in &fresh {
        if series_ids.contains_key(&image.meta.series_uid) {
            continue;
        }
        let series_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO imaging_series
                   (study_id, series_instance_uid, series_number, modality, description, body_part)
               VALUES ($1, $2, $3, $4, $5, $6)
               ON CONFLICT (study_id, series_instance_uid) DO UPDATE
               SET series_number = COALESCE(imaging_series.series_number, EXCLUDED.series_number)
               RETURNING id"#,
        )
        .bind(study_id)
        .bind(&image.meta.series_uid)
        .bind(image.meta.series_number)
        .bind(clean_text(image.meta.modality.as_deref(), 16))
        .bind(clean_text(image.meta.series_description.as_deref(), 200))
        .bind(clean_text(image.meta.body_part.as_deref(), 64))
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| internal(error, "upsert imaging series"))?;
        series_ids.insert(image.meta.series_uid.clone(), series_id);
    }

    // Files first, rows second: a failure removes the files written by this request.
    let planned: Vec<(String, axum::body::Bytes)> = fresh
        .iter()
        .map(|image| {
            (
                format!("{study_id}/{}", Uuid::new_v4()),
                image.bytes.clone(),
            )
        })
        .collect();
    let keys: Vec<String> = planned.iter().map(|(key, _)| key.clone()).collect();
    let written = tokio::task::spawn_blocking(move || -> Result<(), String> {
        let folder = FsPath::new(IMAGING_DIR).join(study_id.to_string());
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        for (key, bytes) in &planned {
            let path = imaging_path(key).ok_or_else(|| "unsafe imaging storage key".to_string())?;
            let sealed = seal_document_bytes(bytes)?;
            write_private(&path, &sealed).map_err(|error| error.to_string())?;
        }
        Ok(())
    })
    .await;
    let stored = async {
        match written {
            Ok(Ok(())) => {}
            Ok(Err(error)) => return Err(internal(error, "write imaging files")),
            Err(error) => return Err(internal(error, "write imaging files task")),
        }
        let mut stored_keys = Vec::with_capacity(fresh.len());
        let mut stored_bytes = 0_i64;
        for (image, key) in fresh.iter().zip(&keys) {
            let inserted = sqlx::query(
                r#"INSERT INTO imaging_instances
                       (study_id, series_id, sop_instance_uid, instance_number, storage_key, file_size,
                        frame_count)
                   VALUES ($1, $2, $3, $4, $5, $6, $7)
                   ON CONFLICT (study_id, sop_instance_uid) DO NOTHING"#,
            )
            .bind(study_id)
            .bind(series_ids[&image.meta.series_uid])
            .bind(&image.meta.sop_uid)
            .bind(image.meta.instance_number)
            .bind(key)
            .bind(image.bytes.len() as i64)
            .bind(frame_count(&image.bytes))
            .execute(&mut *tx)
            .await
            .map_err(|error| internal(error, "insert imaging instance"))?;
            if inserted.rows_affected() == 1 {
                stored_keys.push(key.clone());
                stored_bytes += image.bytes.len() as i64;
            }
        }
        sqlx::query(
            r#"UPDATE imaging_studies
               SET instance_count = instance_count + $2, total_bytes = total_bytes + $3,
                   stored_bytes = stored_bytes + $3,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(study_id)
        .bind(stored_keys.len() as i32)
        .bind(stored_bytes)
        .execute(&mut *tx)
        .await
        .map_err(|error| internal(error, "update imaging study totals"))?;
        if study_created {
            audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "imaging_study_created",
                    Some(auth.user_id),
                    AUDIT_ENTITY,
                    Some(study_id),
                    json!({ "patient_id": patient_id, "uploaded_by": source }),
                ),
            )
            .await
            .map_err(|error| internal(error, "audit imaging study"))?;
        }
        tx.commit()
            .await
            .map_err(|error| internal(error, "commit imaging upload"))?;
        Ok(stored_keys)
    }
    .await;

    let stored_keys = match stored {
        Ok(stored_keys) => stored_keys,
        Err(response) => {
            remove_imaging_blobs(&keys).await;
            return Err(response);
        }
    };
    // Images another request stored a moment earlier lost the race: drop their files.
    let stored_set: HashSet<&String> = stored_keys.iter().collect();
    let orphaned: Vec<String> = keys
        .iter()
        .filter(|key| !stored_set.contains(key))
        .cloned()
        .collect();
    if !orphaned.is_empty() {
        remove_imaging_blobs(&orphaned).await;
    }

    audit_ctx.set_action("imaging_upload");
    audit_ctx.set_entity(AUDIT_ENTITY, study_id);
    audit_ctx.set_context(json!({
        "patient_id": patient_id,
        "stored": stored_keys.len(),
        "duplicates": duplicates + orphaned.len(),
        "uploaded_by": source,
    }));
    Ok(Json(json!({
        "study_id": study_id,
        "stored": stored_keys.len(),
        "duplicates": duplicates + orphaned.len(),
    })))
}

async fn upload_staff(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(audit_ctx): Extension<AuditContext>,
    Path(patient_id): Path<Uuid>,
    multipart: Multipart,
) -> Result<Json<Value>, Response> {
    require_staff_write(&state, &auth, patient_id).await?;
    store_batch(&state, &auth, &audit_ctx, patient_id, "staff", multipart).await
}

async fn upload_portal(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(audit_ctx): Extension<AuditContext>,
    multipart: Multipart,
) -> Result<Json<Value>, Response> {
    auth.require_exact_role(&[Role::Patient])?;
    let patient_id = resolve_self_patient_id(&state, &auth).await?;
    store_batch(&state, &auth, &audit_ctx, patient_id, "patient", multipart).await
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

async fn list_studies(
    state: &AppState,
    patient_id: Uuid,
    for_patient: bool,
    trashed: bool,
) -> Result<Json<Value>, Response> {
    // A patient sees what staff released and what the patient uploaded.
    let rows = sqlx::query(
        r#"SELECT s.id, s.study_date, s.description, s.institution, s.source,
                  s.patient_visible, s.instance_count, s.total_bytes, s.created_at,
                  s.stored_bytes, s.compression_state, s.deleted_at,
                  u.name AS uploaded_by_name,
                  (SELECT COUNT(*) FROM imaging_series se WHERE se.study_id = s.id) AS series_count,
                  (SELECT COALESCE(array_agg(DISTINCT se.modality ORDER BY se.modality)
                                   FILTER (WHERE se.modality IS NOT NULL), '{}')
                   FROM imaging_series se WHERE se.study_id = s.id) AS modalities
           FROM imaging_studies s
           LEFT JOIN users u ON u.id = s.uploaded_by
           WHERE s.patient_id = $1
             AND (NOT $2 OR s.patient_visible OR s.source = 'patient')
             AND (s.deleted_at IS NOT NULL) = $3
           ORDER BY s.study_date DESC NULLS LAST, s.created_at DESC"#,
    )
    .bind(patient_id)
    .bind(for_patient)
    .bind(trashed)
    .fetch_all(&state.db)
    .await
    .map_err(|error| internal(error, "list imaging studies"))?;
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            let mut item = json!({
                "id": row.get::<Uuid, _>("id"),
                "study_date": row.get::<Option<NaiveDate>, _>("study_date"),
                "description": row.get::<Option<String>, _>("description"),
                "institution": row.get::<Option<String>, _>("institution"),
                "modalities": row.get::<Vec<String>, _>("modalities"),
                "series_count": row.get::<i64, _>("series_count"),
                "instance_count": row.get::<i32, _>("instance_count"),
                "total_bytes": row.get::<i64, _>("total_bytes"),
                "uploaded_by_patient": row.get::<String, _>("source") == "patient",
                "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
            });
            item["archived"] = json!(
                row.get::<Option<String>, _>("compression_state")
                    .is_some()
            );
            if !for_patient {
                item["patient_visible"] = json!(row.get::<bool, _>("patient_visible"));
                item["stored_bytes"] = json!(row.get::<Option<i64>, _>("stored_bytes"));
                item["compression_state"] =
                    json!(row.get::<Option<String>, _>("compression_state"));
                item["deleted_at"] = json!(
                    row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("deleted_at")
                        .map(|at| at.to_rfc3339())
                );
                item["uploaded_by_name"] = json!(row.get::<Option<String>, _>("uploaded_by_name"));
            }
            item
        })
        .collect();
    let count = items.len();
    Ok(Json(json!({ "items": items, "count": count })))
}

/// Why the study is asked for: taking the files away is recorded as such.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StudyPurpose {
    #[default]
    View,
    Download,
}

#[derive(Default, Deserialize)]
struct StudyQuery {
    #[serde(default)]
    purpose: StudyPurpose,
}

async fn study_detail(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    study_id: Uuid,
    for_patient: bool,
    purpose: StudyPurpose,
) -> Result<Json<Value>, Response> {
    let study = sqlx::query(
        r#"SELECT s.id, s.study_date, s.description, s.institution,
                  s.compression_state IS NOT NULL AS archived
           FROM imaging_studies s
           WHERE s.id = $1 AND s.patient_id = $2 AND s.deleted_at IS NULL
             AND (NOT $3 OR s.patient_visible OR s.source = 'patient')"#,
    )
    .bind(study_id)
    .bind(patient_id)
    .bind(for_patient)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| internal(error, "load imaging study"))?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Study not found"))?;
    // In the archive: it has to be unpacked before anybody looks at it.
    if study.get::<bool, _>("archived") {
        return Err(coded(
            StatusCode::CONFLICT,
            "imaging_study_archived",
            "The study is in the archive",
        ));
    }

    if let Err(error) = count_missing_frames(&state.db, Some(study_id)).await {
        tracing::warn!(%error, %study_id, "count the frames of stored images");
    }
    let rows = sqlx::query(
        r#"SELECT se.id AS series_id, se.series_number, se.modality, se.description, se.body_part,
                  i.id AS instance_id, i.frame_count
           FROM imaging_series se
           JOIN imaging_instances i ON i.series_id = se.id
           WHERE se.study_id = $1
           ORDER BY se.series_number NULLS LAST, se.created_at, se.id,
                    i.instance_number NULLS LAST, i.sop_instance_uid"#,
    )
    .bind(study_id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| internal(error, "load imaging series"))?;
    let mut series: Vec<Value> = Vec::new();
    let mut current: Option<Uuid> = None;
    for row in &rows {
        let series_id: Uuid = row.get("series_id");
        if current != Some(series_id) {
            current = Some(series_id);
            series.push(json!({
                "id": series_id,
                "series_number": row.get::<Option<i32>, _>("series_number"),
                "modality": row.get::<Option<String>, _>("modality"),
                "description": row.get::<Option<String>, _>("description"),
                "body_part": row.get::<Option<String>, _>("body_part"),
                "instance_ids": [],
                "frame_counts": [],
            }));
        }
        let values = [
            ("instance_ids", json!(row.get::<Uuid, _>("instance_id"))),
            (
                "frame_counts",
                json!(row.get::<Option<i32>, _>("frame_count").unwrap_or(1)),
            ),
        ];
        for (name, value) in values {
            if let Some(Value::Array(list)) = series.last_mut().and_then(|item| item.get_mut(name))
            {
                list.push(value);
            }
        }
    }

    // One record per opened study, not one per image: who looked at which examination.
    let event = audit::domain_event(
        match purpose {
            StudyPurpose::View => "imaging_study_opened",
            StudyPurpose::Download => "imaging_study_downloaded",
        },
        Some(auth.user_id),
        AUDIT_ENTITY,
        Some(study_id),
        json!({
            "patient_id": patient_id,
            "opened_by": if for_patient { "patient" } else { "staff" },
        }),
    );
    let mut conn = state
        .db
        .acquire()
        .await
        .map_err(|error| internal(error, "record imaging study view"))?;
    audit::write_in_transaction(&mut conn, &event)
        .await
        .map_err(|error| internal(error, "record imaging study view"))?;

    Ok(Json(json!({
        "id": study.get::<Uuid, _>("id"),
        "study_date": study.get::<Option<NaiveDate>, _>("study_date"),
        "description": study.get::<Option<String>, _>("description"),
        "institution": study.get::<Option<String>, _>("institution"),
        "series": series,
    })))
}

#[derive(Default, Deserialize)]
struct ListQuery {
    /// The studies in the trash instead of the kept ones.
    #[serde(default)]
    trash: bool,
}

#[derive(Default, Deserialize)]
struct ImagingPatientsQuery {
    search: Option<String>,
}

/// The patients behind the images. A search also finds patients without images, so
/// that a disc can be filed from here.
async fn list_imaging_patients(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ImagingPatientsQuery>,
) -> Result<Json<Value>, Response> {
    auth.require_exact_role(&[Role::Ceo])?;
    let search = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            value
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        });
    let items: Vec<Value> = sqlx::query_scalar(
        r#"SELECT jsonb_build_object(
                      'id', p.id,
                      'patient_id', p.patient_id,
                      'name', btrim(concat_ws(' ', p.first_name, p.last_name)),
                      'birth_date', p.birth_date,
                      'study_count', images.studies,
                      'last_study_date', images.latest)
             FROM patients p
             LEFT JOIN LATERAL (
                 SELECT COUNT(*) AS studies,
                        MAX(COALESCE(s.study_date, (s.created_at AT TIME ZONE 'Europe/Berlin')::date)) AS latest
                 FROM imaging_studies s
                 WHERE s.patient_id = p.id AND s.deleted_at IS NULL
             ) images ON true
            WHERE p.lifecycle_status <> 'deleted'
              AND (images.studies > 0 OR $1::text IS NOT NULL)
              AND ($1::text IS NULL
                   OR concat_ws(' ', p.first_name, p.last_name, p.first_name, p.patient_id)
                      ILIKE '%' || $1 || '%')
            ORDER BY images.studies > 0 DESC, images.latest DESC NULLS LAST,
                     p.last_name, p.first_name, p.id
            LIMIT 200"#,
    )
    .bind(search)
    .fetch_all(&state.db)
    .await
    .map_err(|error| internal(error, "list patients with images"))?;
    Ok(Json(json!({ "items": items })))
}

async fn list_staff(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>, Response> {
    require_staff_read(&state, &auth, patient_id).await?;
    list_studies(&state, patient_id, false, query.trash).await
}

async fn detail_staff(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, study_id)): Path<(Uuid, Uuid)>,
    Query(query): Query<StudyQuery>,
) -> Result<Json<Value>, Response> {
    require_staff_read(&state, &auth, patient_id).await?;
    study_detail(&state, &auth, patient_id, study_id, false, query.purpose).await
}

async fn list_portal(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Result<Json<Value>, Response> {
    auth.require_exact_role(&[Role::Patient])?;
    let patient_id = resolve_self_patient_id(&state, &auth).await?;
    list_studies(&state, patient_id, true, false).await
}

async fn detail_portal(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(study_id): Path<Uuid>,
    Query(query): Query<StudyQuery>,
) -> Result<Json<Value>, Response> {
    auth.require_exact_role(&[Role::Patient])?;
    let patient_id = resolve_self_patient_id(&state, &auth).await?;
    study_detail(&state, &auth, patient_id, study_id, true, query.purpose).await
}

/// One image file for the viewer. The same address serves staff and the patient; the
/// study it belongs to decides who may load it.
async fn instance_file(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(instance_id): Path<Uuid>,
) -> Result<Response, Response> {
    let is_patient = auth.role == Role::Patient;
    if !is_patient {
        auth.require_exact_role(&[Role::Ceo])?;
    }
    let row = sqlx::query(
        r#"SELECT i.storage_key, s.patient_id,
                  (s.patient_visible OR s.source = 'patient') AS patient_may_see
           FROM imaging_instances i
           JOIN imaging_studies s ON s.id = i.study_id
           WHERE i.id = $1 AND s.deleted_at IS NULL"#,
    )
    .bind(instance_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| internal(error, "load imaging instance"))?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Image not found"))?;
    let patient_id: Uuid = row.get("patient_id");
    if is_patient {
        let own_patient_id = resolve_self_patient_id(&state, &auth).await?;
        if own_patient_id != patient_id || !row.get::<bool, _>("patient_may_see") {
            return Err(err(StatusCode::NOT_FOUND, "Image not found"));
        }
    } else if !has_patient_access(&state, &auth, patient_id).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let path = imaging_path(&row.get::<String, _>("storage_key"))
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Image not found"))?;
    let sealed = tokio::fs::read(&path).await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            err(StatusCode::NOT_FOUND, "Image not found")
        } else {
            internal(error, "read imaging file")
        }
    })?;
    let bytes =
        tokio::task::spawn_blocking(move || open_document_bytes(sealed).and_then(unpack_image))
            .await
            .map_err(|error| internal(error, "open imaging file task"))?
            .map_err(|error| internal(error, "open imaging file"))?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/dicom"),
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

// ---------------------------------------------------------------------------
// Release to the patient, delete
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct VisibilityInput {
    visible: bool,
}

async fn set_patient_visibility(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, study_id)): Path<(Uuid, Uuid)>,
    Json(input): Json<VisibilityInput>,
) -> Result<Json<Value>, Response> {
    require_staff_write(&state, &auth, patient_id).await?;
    ensure_patient_processing_allows(&state, patient_id, "releasing medical images").await?;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| internal(error, "begin imaging visibility"))?;
    let changed = sqlx::query(
        r#"UPDATE imaging_studies
           SET patient_visible = $3, patient_visible_changed_at = now(),
               patient_visible_changed_by = $4, updated_at = now()
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
             AND patient_visible IS DISTINCT FROM $3"#,
    )
    .bind(study_id)
    .bind(patient_id)
    .bind(input.visible)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| internal(error, "update imaging visibility"))?;
    if changed.rows_affected() == 0 {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM imaging_studies WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL)",
        )
        .bind(study_id)
        .bind(patient_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| internal(error, "check imaging study"))?;
        if !exists {
            return Err(err(StatusCode::NOT_FOUND, "Study not found"));
        }
    } else {
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                if input.visible {
                    "imaging_study_released_to_patient"
                } else {
                    "imaging_study_hidden_from_patient"
                },
                Some(auth.user_id),
                AUDIT_ENTITY,
                Some(study_id),
                json!({ "patient_id": patient_id }),
            ),
        )
        .await
        .map_err(|error| internal(error, "audit imaging visibility"))?;
    }
    tx.commit()
        .await
        .map_err(|error| internal(error, "commit imaging visibility"))?;
    Ok(Json(
        json!({ "id": study_id, "patient_visible": input.visible }),
    ))
}

/// Into the trash or back out of it. In the trash a study is hidden from every list and
/// from the patient, its images cannot be opened, and its files stay on disk.
async fn set_trashed(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    study_id: Uuid,
    trashed: bool,
) -> Result<Json<Value>, Response> {
    require_staff_write(state, auth, patient_id).await?;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| internal(error, "begin imaging trash"))?;
    let changed = sqlx::query(
        r#"UPDATE imaging_studies
           SET deleted_at = CASE WHEN $3 THEN now() END,
               deleted_by = CASE WHEN $3 THEN $4::uuid END,
               updated_at = now()
           WHERE id = $1 AND patient_id = $2 AND (deleted_at IS NOT NULL) <> $3"#,
    )
    .bind(study_id)
    .bind(patient_id)
    .bind(trashed)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| internal(error, "update imaging trash"))?;
    if changed.rows_affected() == 0 {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM imaging_studies WHERE id = $1 AND patient_id = $2)",
        )
        .bind(study_id)
        .bind(patient_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| internal(error, "check imaging study"))?;
        if !exists {
            return Err(err(StatusCode::NOT_FOUND, "Study not found"));
        }
    } else {
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                if trashed {
                    "imaging_study_trashed"
                } else {
                    "imaging_study_restored"
                },
                Some(auth.user_id),
                AUDIT_ENTITY,
                Some(study_id),
                json!({ "patient_id": patient_id }),
            ),
        )
        .await
        .map_err(|error| internal(error, "audit imaging trash"))?;
    }
    tx.commit()
        .await
        .map_err(|error| internal(error, "commit imaging trash"))?;
    Ok(Json(json!({ "id": study_id, "in_trash": trashed })))
}

async fn trash_study(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, study_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, Response> {
    set_trashed(&state, &auth, patient_id, study_id, true).await
}

async fn restore_study(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, study_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, Response> {
    set_trashed(&state, &auth, patient_id, study_id, false).await
}

/// Packs the files of one study, or unpacks them again, a few at a time, and records
/// the result. Runs after the request has answered: a large study takes minutes.
async fn repack_study_files(
    pool: sqlx::PgPool,
    actor: Uuid,
    patient_id: Uuid,
    study_id: Uuid,
    pack: bool,
) {
    let outcome: Result<(), sqlx::Error> = async {
        let pending: Vec<(Uuid, String)> = sqlx::query_as(
            r#"SELECT id, storage_key FROM imaging_instances
               WHERE study_id = $1 AND (stored_size IS NULL) = $2 ORDER BY id"#,
        )
        .bind(study_id)
        .bind(pack)
        .fetch_all(&pool)
        .await?;
        let mut failed = 0_usize;
        for chunk in pending.chunks(PACK_PARALLEL) {
            let mut workers = tokio::task::JoinSet::new();
            for (id, storage_key) in chunk.iter().cloned() {
                workers.spawn_blocking(move || {
                    let path = imaging_path(&storage_key)?;
                    let done = if pack {
                        pack_image_file(&path).map(Some)
                    } else {
                        unpack_image_file(&path).map(|()| None)
                    };
                    match done {
                        Ok(size) => Some((id, size)),
                        Err(error) => {
                            tracing::warn!(%error, path = %path.display(), "repack imaging file");
                            None
                        }
                    }
                });
            }
            let (mut ids, mut sizes): (Vec<Uuid>, Vec<Option<i64>>) = (Vec::new(), Vec::new());
            while let Some(done) = workers.join_next().await {
                if let Ok(Some((id, size))) = done {
                    ids.push(id);
                    sizes.push(size);
                }
            }
            let kept: HashSet<Uuid> = sqlx::query_scalar(
                r#"UPDATE imaging_instances i SET stored_size = done.size
                   FROM UNNEST($1::uuid[], $2::bigint[]) AS done(id, size)
                   WHERE i.id = done.id
                   RETURNING i.id"#,
            )
            .bind(&ids)
            .bind(&sizes)
            .fetch_all(&pool)
            .await?
            .into_iter()
            .collect();
            failed += chunk.len() - ids.len();
            // The patient's data was erased meanwhile: a file just written back must not
            // outlive its row. Only files this run has just written are touched; one that
            // failed keeps its original and its row.
            let gone: Vec<String> = chunk
                .iter()
                .filter(|(id, _)| ids.contains(id) && !kept.contains(id))
                .map(|(_, storage_key)| storage_key.clone())
                .collect();
            if !gone.is_empty() {
                remove_imaging_blobs(&gone).await;
                return Ok(());
            }
        }
        // Packed: in the archive once every file is done. Unpacked: out of it once every
        // file is back; otherwise the study stays where it was for another run.
        let state_after = match (pack, failed == 0) {
            (true, true) | (false, false) => Some("done"),
            (true, false) | (false, true) => None,
        };
        let mut tx = pool.begin().await?;
        let totals: Option<(i64, i64)> = sqlx::query_as(
            r#"UPDATE imaging_studies s
               SET stored_bytes = CASE WHEN sizes.packed THEN sizes.stored END,
                   compression_state = $2,
                   compressed_at = now(), updated_at = now()
               FROM (SELECT COALESCE(SUM(COALESCE(stored_size, file_size)), 0)::BIGINT AS stored,
                            COALESCE(bool_or(stored_size IS NOT NULL), FALSE) AS packed
                     FROM imaging_instances WHERE study_id = $1) AS sizes
               WHERE s.id = $1
               RETURNING s.total_bytes, COALESCE(s.stored_bytes, s.total_bytes)"#,
        )
        .bind(study_id)
        .bind(state_after)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((original, stored)) = totals else {
            return Ok(());
        };
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                if pack {
                    "imaging_study_compressed"
                } else {
                    "imaging_study_decompressed"
                },
                Some(actor),
                AUDIT_ENTITY,
                Some(study_id),
                json!({
                    "patient_id": patient_id,
                    "bytes_original": original,
                    "bytes_stored": stored,
                    "files_failed": failed,
                }),
            ),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
    .await;
    if let Err(error) = outcome {
        tracing::warn!(%error, %study_id, "repack imaging study");
        if let Err(error) = sqlx::query(
            r#"UPDATE imaging_studies
               SET compression_state = CASE WHEN compression_state = 'unpacking' THEN 'done' END
               WHERE id = $1 AND compression_state IN ('running', 'unpacking')"#,
        )
        .bind(study_id)
        .execute(&pool)
        .await
        {
            tracing::warn!(%error, %study_id, "reset imaging packing state");
        }
    }
}

/// Starts packing (into the archive) or unpacking (out of it). A study in the archive
/// shows what it weighs and cannot be opened until it is unpacked.
async fn start_repack(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    study_id: Uuid,
    pack: bool,
) -> Result<(StatusCode, Json<Value>), Response> {
    require_staff_write(state, auth, patient_id).await?;
    let working = if pack { "running" } else { "unpacking" };
    let started = sqlx::query(
        r#"UPDATE imaging_studies SET compression_state = $3, updated_at = now()
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
             AND compression_state IS NOT DISTINCT FROM $4"#,
    )
    .bind(study_id)
    .bind(patient_id)
    .bind(working)
    .bind(if pack { None } else { Some("done") })
    .execute(&state.db)
    .await
    .map_err(|error| internal(error, "start imaging packing"))?;
    if started.rows_affected() == 0 {
        let current: Option<Option<String>> = sqlx::query_scalar(
            r#"SELECT compression_state FROM imaging_studies
               WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL"#,
        )
        .bind(study_id)
        .bind(patient_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| internal(error, "check imaging packing"))?;
        return match current {
            None => Err(err(StatusCode::NOT_FOUND, "Study not found")),
            Some(current) if current.as_deref() == Some(working) => Ok((
                StatusCode::ACCEPTED,
                Json(json!({ "id": study_id, "compression_state": working })),
            )),
            Some(_) => Err(coded(
                StatusCode::CONFLICT,
                "imaging_study_busy",
                "The study is in another state",
            )),
        };
    }
    tokio::spawn(repack_study_files(
        state.db.clone(),
        auth.user_id,
        patient_id,
        study_id,
        pack,
    ));
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "id": study_id, "compression_state": working })),
    ))
}

async fn compress_study(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, study_id)): Path<(Uuid, Uuid)>,
) -> Result<(StatusCode, Json<Value>), Response> {
    start_repack(&state, &auth, patient_id, study_id, true).await
}

async fn decompress_study(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, study_id)): Path<(Uuid, Uuid)>,
) -> Result<(StatusCode, Json<Value>), Response> {
    start_repack(&state, &auth, patient_id, study_id, false).await
}

/// Deletes the study and its files for good.
async fn delete_study(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, study_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, Response> {
    require_staff_write(&state, &auth, patient_id).await?;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| internal(error, "begin imaging delete"))?;
    // A packing run still writes files of this study; deleting under it would leave
    // files behind.
    let packing: Option<bool> = sqlx::query_scalar(
        r#"SELECT COALESCE(compression_state IN ('running', 'unpacking'), FALSE) FROM imaging_studies
           WHERE id = $1 AND patient_id = $2 FOR UPDATE"#,
    )
    .bind(study_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| internal(error, "lock imaging study"))?;
    match packing {
        None => return Err(err(StatusCode::NOT_FOUND, "Study not found")),
        Some(true) => {
            return Err(coded(
                StatusCode::CONFLICT,
                "imaging_study_busy",
                "The study is being packed",
            ));
        }
        Some(false) => {}
    }
    let keys: Vec<String> = sqlx::query_scalar(
        r#"SELECT i.storage_key
           FROM imaging_instances i
           JOIN imaging_studies s ON s.id = i.study_id
           WHERE s.id = $1 AND s.patient_id = $2"#,
    )
    .bind(study_id)
    .bind(patient_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| internal(error, "load imaging files"))?;
    let deleted = sqlx::query("DELETE FROM imaging_studies WHERE id = $1 AND patient_id = $2")
        .bind(study_id)
        .bind(patient_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| internal(error, "delete imaging study"))?;
    if deleted.rows_affected() == 0 {
        return Err(err(StatusCode::NOT_FOUND, "Study not found"));
    }
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "imaging_study_deleted",
            Some(auth.user_id),
            AUDIT_ENTITY,
            Some(study_id),
            json!({ "patient_id": patient_id, "image_count": keys.len() }),
        ),
    )
    .await
    .map_err(|error| internal(error, "audit imaging delete"))?;
    tx.commit()
        .await
        .map_err(|error| internal(error, "commit imaging delete"))?;
    remove_imaging_blobs(&keys).await;
    Ok(Json(json!({ "deleted": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_keys_never_leave_the_imaging_folder() {
        let study = Uuid::new_v4();
        let image = Uuid::new_v4();
        let path = imaging_path(&format!("{study}/{image}")).unwrap();
        assert!(path.starts_with(IMAGING_DIR));
        for unsafe_key in [
            "",
            "a/b",
            "../x",
            &format!("{study}/../{image}"),
            &format!("{study}"),
        ] {
            assert!(imaging_path(unsafe_key).is_none(), "{unsafe_key}");
        }
    }

    #[test]
    fn films_are_counted_from_the_header() {
        let file = |body: &[u8]| {
            let mut file = vec![0_u8; 128];
            file.extend_from_slice(b"DICM");
            file.extend_from_slice(body);
            file
        };
        assert_eq!(frame_count(&file(b"\x28\x00\x08\x00IS\x04\x00120 ")), 120);
        assert_eq!(
            frame_count(&file(b"\x28\x00\x08\x00\x02\x00\x00\x0045")),
            45
        );
        assert_eq!(frame_count(&file(b"no such field")), 1);
        // Pixels that happen to look like the field are not the header.
        assert_eq!(
            frame_count(&file(b"\xE0\x7F\x10\x00OW\x28\x00\x08\x00IS\x02\x0099")),
            1
        );
        assert_eq!(frame_count(b"short"), 1);
        // No more pictures than the file has bytes.
        assert!(frame_count(&file(b"\x28\x00\x08\x00IS\x0A\x002000000000")) < 200);
    }

    #[test]
    fn only_files_with_the_dicom_marker_are_accepted() {
        let mut file = vec![0_u8; 128];
        file.extend_from_slice(b"DICM");
        assert!(is_dicom_file(&file));
        assert!(!is_dicom_file(b"MZ not an image"));
        assert!(!is_dicom_file(&[0_u8; 131]));
    }

    #[test]
    fn identifiers_and_dates_from_the_browser_are_checked() {
        assert!(valid_uid("1.2.840.10008.5.1.4.1.1.2"));
        assert!(!valid_uid(""));
        assert!(!valid_uid("1.2/../3"));
        assert!(!valid_uid(&"1".repeat(65)));
        assert_eq!(
            parse_study_date(Some("20261112")),
            NaiveDate::from_ymd_opt(2026, 11, 12)
        );
        assert_eq!(parse_study_date(Some("nonsense")), None);
        assert_eq!(
            clean_text(Some("  CT\u{0} Thorax \n"), 200).as_deref(),
            Some("CT Thorax")
        );
    }
}
