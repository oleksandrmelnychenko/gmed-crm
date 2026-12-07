//! `POST /documents/{id}/identity-recognition`: reads the machine readable
//! zone of an uploaded identity scan (passport, ID card, residence permit)
//! and answers with the values as a proposal for the form.
//!
//! * Access is the file's own: whoever may take a copy of the scan
//!   (`GET /documents/{id}/download`, the same checks) may have it read.
//!   Medical files are refused.
//! * The lead's cabinet has its own route,
//!   `POST /me/lead-requests/{lead_id}/documents/{document_id}/identity-recognition`:
//!   whoever fills the request (the lead, a parent, staff for the client)
//!   has a copy of the identity document of the lead or of a representative
//!   read, never another file. A representative's copy the request takes
//!   over without an upload of its own (from an earlier request of the same
//!   patient, or a parent's patient record) counts as that representative's.
//! * Nothing is stored and nothing is written to the log: staff see the
//!   values, confirm or correct them, and the form's own save stores them.
//! * The reading is recorded like a download (who had which scan read, and
//!   whether the check digits held), without any value of the document.

use std::{
    collections::{HashMap, VecDeque},
    net::SocketAddr,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{ConnectInfo, Extension, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use sqlx::Row;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::documents::{StaffDocumentCopy, load_staff_document_copy};
use crate::routes::lead_portal_intake as intake;
use crate::routes::lead_representatives;
use crate::services::identity_recognition::{self, RecognitionError};
use crate::services::mrz::MrzData;
use crate::state::AppState;

const RATE_LIMIT_WINDOW: Duration = Duration::from_secs(60);
const RATE_LIMIT_STAFF_USER_PER_MIN: usize = 20;
const RATE_LIMIT_STAFF_IP_PER_MIN: usize = 40;
const RATE_LIMIT_CABINET_USER_PER_MIN: usize = 8;
const RATE_LIMIT_CABINET_IP_PER_MIN: usize = 15;
const RATE_LIMIT_MAX_BUCKETS: usize = 4096;
const CABINET_OCR_WAIT: Duration = Duration::from_secs(10);

type RateLimitBuckets = Mutex<HashMap<String, VecDeque<Instant>>>;
static RATE_LIMITS: OnceLock<RateLimitBuckets> = OnceLock::new();
/// Keep cabinet identity OCR bounded to one concurrent run so portal traffic
/// cannot starve staff document OCR workers.
static CABINET_IDENTITY_SLOTS: OnceLock<Semaphore> = OnceLock::new();

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/documents/{id}/identity-recognition",
            post(recognize_identity_document),
        )
        .route(
            "/me/lead-requests/{lead_id}/documents/{document_id}/identity-recognition",
            post(recognize_my_identity_document),
        )
}

fn no_store_headers() -> [(header::HeaderName, &'static str); 3] {
    [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::PRAGMA, "no-cache"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ]
}

fn check_rate_limit(key: &str, max_requests: usize, now: Instant) -> bool {
    let Ok(mut buckets) = RATE_LIMITS.get_or_init(Default::default).lock() else {
        return true;
    };
    if buckets.len() >= RATE_LIMIT_MAX_BUCKETS {
        buckets.retain(|_, entries| {
            entries.retain(|ts| now.duration_since(*ts) < RATE_LIMIT_WINDOW);
            !entries.is_empty()
        });
    }
    let entries = buckets.entry(key.to_string()).or_default();
    while entries
        .front()
        .is_some_and(|ts| now.duration_since(*ts) >= RATE_LIMIT_WINDOW)
    {
        entries.pop_front();
    }
    if entries.len() >= max_requests {
        return false;
    }
    entries.push_back(now);
    true
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        no_store_headers(),
        Json(json!({ "error": code, "code": code, "message": message })),
    )
        .into_response()
}

pub(crate) fn recognition_error_response(error_kind: RecognitionError) -> Response {
    match error_kind {
        RecognitionError::UnsupportedFile => error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "unsupported_file",
            "Only PDF and image files can be read",
        ),
        RecognitionError::Unavailable => error(
            StatusCode::SERVICE_UNAVAILABLE,
            "recognition_unavailable",
            "Document recognition is not available on this server",
        ),
        RecognitionError::Failed => error(
            StatusCode::BAD_GATEWAY,
            "recognition_failed",
            "The document could not be read",
        ),
    }
}

/// `verified` when every check digit holds, `unverified` when a zone was
/// read but a digit fails, `not_found` without a zone.
pub(crate) fn recognition_status(found: Option<&MrzData>) -> &'static str {
    match found {
        Some(data) if data.checks.all() => "verified",
        Some(_) => "unverified",
        None => "not_found",
    }
}

/// The answer for the form: the document's fields under the form's names,
/// the holder's data apart. A value the zone leaves open is `null`.
pub(crate) fn recognition_json(found: Option<&MrzData>) -> Value {
    let status = recognition_status(found);
    let Some(data) = found else {
        return json!({ "status": status });
    };
    json!({
        "status": status,
        "format": data.format,
        "checks": data.checks,
        "names_truncated": data.names_truncated,
        "document": {
            "id_document_type": data.document_type,
            "id_document_number": data.document_number,
            "id_issuing_country": data.issuing_country,
            "id_valid_until": data.valid_until,
            // Read from the printed part of the page, not from the zone.
            "id_issued_on": data.visual.issued_on,
            "id_issuing_authority": data.visual.issuing_authority,
        },
        // Whether the two printed values may be ticked by themselves: the
        // date fits the zone's date of expiry; the authority was found under
        // its label and read surely.
        "visual": {
            "issued_on_confirmed": data.visual.issued_on_confirmed,
            "issuing_authority_confident": data.visual.issuing_authority_confident,
        },
        "holder": {
            "last_name": data.surname,
            "first_name": data.given_names,
            "date_of_birth": data.birth_date,
            "legal_sex": data.sex,
            "citizenship": data.nationality,
        },
    })
}

async fn recognize_identity_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Path(id): Path<Uuid>,
) -> Response {
    let now = Instant::now();
    if !check_rate_limit(
        &format!("staff:user:{}", auth.user_id),
        RATE_LIMIT_STAFF_USER_PER_MIN,
        now,
    ) {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_exceeded",
            "Too many identity recognition requests; try again shortly",
        );
    }
    if let Some(ip) =
        crate::rate_limit::effective_client_ip(&headers, peer.map(|Extension(c)| c.0.ip()))
        && !check_rate_limit(
            &format!("staff:ip:{}", ip.to_canonical()),
            RATE_LIMIT_STAFF_IP_PER_MIN,
            now,
        )
    {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_exceeded",
            "Too many identity recognition requests; try again shortly",
        );
    }

    let StaffDocumentCopy { row, data, .. } =
        match load_staff_document_copy(&state, &auth, id).await {
            Ok(copy) => copy,
            Err(response) => return response,
        };
    if row.try_get::<bool, _>("is_medical").unwrap_or(false) {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "not_an_identity_document",
            "Only identity documents can be read",
        );
    }

    let found = match identity_recognition::recognize(&data, crate::app_time::today()).await {
        Ok(found) => found,
        Err(error_kind) => {
            tracing::warn!(document_id = %id, reason = ?error_kind, "identity recognition failed");
            return recognition_error_response(error_kind);
        }
    };

    // Recorded before the values go out, like a download: no value of the
    // document, only that it was read and whether the check digits held.
    let event = audit::domain_event(
        "identity_document_recognized",
        Some(auth.user_id),
        "document",
        Some(id),
        json!({
            "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
            "lead_id": row.try_get::<Option<Uuid>, _>("lead_id").unwrap_or_default()
                .or(row.try_get::<Option<Uuid>, _>("upload_lead_id").unwrap_or_default()),
            "outcome": recognition_status(found.as_ref()),
        }),
    );
    let recorded = async {
        let mut conn = state.db.acquire().await?;
        audit::write_in_transaction(&mut conn, &event).await
    }
    .await;
    if let Err(error_value) = recorded {
        tracing::error!(error = %error_value, document_id = %id, "record identity recognition");
        return error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Failed to record the recognition",
        );
    }

    (no_store_headers(), Json(recognition_json(found.as_ref()))).into_response()
}

/// The cabinet: a copy of the identity document of the lead or of a person
/// who acts for the lead, read for whoever fills the request. The file is
/// found only among the request's identity copies, so no other document is
/// ever read this way.
async fn recognize_my_identity_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Path((lead_id, document_id)): Path<(Uuid, Uuid)>,
) -> Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    let now = Instant::now();
    if !check_rate_limit(
        &format!("cabinet:user:{}", auth.user_id),
        RATE_LIMIT_CABINET_USER_PER_MIN,
        now,
    ) {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_exceeded",
            "Too many identity recognition requests; try again shortly",
        );
    }
    if let Some(ip) =
        crate::rate_limit::effective_client_ip(&headers, peer.map(|Extension(c)| c.0.ip()))
        && !check_rate_limit(
            &format!("cabinet:ip:{}", ip.to_canonical()),
            RATE_LIMIT_CABINET_IP_PER_MIN,
            now,
        )
    {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_exceeded",
            "Too many identity recognition requests; try again shortly",
        );
    }
    let not_found = || error(StatusCode::NOT_FOUND, "not_found", "Document not found");
    match intake::my_lead_access(&state, lead_id, auth.user_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return not_found(),
        Err(error_value) => return intake::internal(error_value, "check request access"),
    }
    let upload = match sqlx::query(
        r#"SELECT d.storage_key, d.mime_type
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.document_id = $1
             AND u.lead_id = $2
             AND u.kind IN ('identity', 'representative_identity')
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL"#,
    )
    .bind(document_id)
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(found) => found,
        Err(error_value) => return intake::internal(error_value, "load identity upload"),
    };
    // A representative's copy the request references instead of an upload
    // of its own (owner 2026-11-13: «OCR everywhere»): the checked copy of a
    // still valid document taken over from an earlier request of the same
    // patient, or a parent's passport in the own patient record. The
    // representation lists exactly these for the request, so nothing else
    // is reachable this way.
    let upload = match upload {
        Some(row) => Some(row),
        None => match referenced_representative_copy(&state, lead_id, document_id).await {
            Ok(found) => found,
            Err(error_value) => {
                return intake::internal(error_value, "load referenced identity copy");
            }
        },
    };
    let Some(storage_key) = upload.as_ref().and_then(|row| {
        row.try_get::<Option<String>, _>("storage_key")
            .ok()
            .flatten()
    }) else {
        return not_found();
    };
    let mime_type = upload
        .as_ref()
        .and_then(|row| row.try_get::<Option<String>, _>("mime_type").ok().flatten());
    let Ok(data) = crate::routes::documents::read_document_storage_bytes(
        document_id,
        &storage_key,
        mime_type.as_deref(),
        None,
        None,
    )
    .await
    else {
        return not_found();
    };

    let _cabinet_permit = match tokio::time::timeout(
        CABINET_OCR_WAIT,
        CABINET_IDENTITY_SLOTS
            .get_or_init(|| Semaphore::new(1))
            .acquire(),
    )
    .await
    {
        Ok(Ok(permit)) => permit,
        Ok(Err(_)) => return recognition_error_response(RecognitionError::Unavailable),
        Err(_) => {
            return error(
                StatusCode::TOO_MANY_REQUESTS,
                "recognition_busy",
                "Document recognition is busy; try again shortly",
            );
        }
    };

    let found = match identity_recognition::recognize(&data, crate::app_time::today()).await {
        Ok(found) => found,
        Err(error_kind) => {
            tracing::warn!(document_id = %document_id, reason = ?error_kind, "cabinet identity recognition failed");
            return recognition_error_response(error_kind);
        }
    };
    let event = audit::domain_event(
        "identity_document_recognized",
        Some(auth.user_id),
        "document",
        Some(document_id),
        json!({
            "lead_id": lead_id,
            "outcome": recognition_status(found.as_ref()),
        }),
    );
    let recorded = async {
        let mut conn = state.db.acquire().await?;
        audit::write_in_transaction(&mut conn, &event).await
    }
    .await;
    if let Err(error_value) = recorded {
        return intake::internal(error_value, "record cabinet identity recognition");
    }
    (no_store_headers(), Json(recognition_json(found.as_ref()))).into_response()
}

/// The stored file of an identity copy that the request references without an
/// upload of its own (`from_earlier_request`, `from_patient_record`, or
/// `from_other_request` — either for a representative or for an adult lead's
/// own reused passport); `None` for any other document.
async fn referenced_representative_copy(
    state: &AppState,
    lead_id: Uuid,
    document_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let rep_referenced = lead_representatives::load(&mut conn, lead_id)
        .await?
        .is_some_and(|loaded| {
            loaded.uploads.iter().any(|upload| {
                upload.document_id == document_id
                    && upload.kind == lead_representatives::UPLOAD_IDENTITY
                    && (upload.from_earlier_request
                        || upload.from_patient_record
                        || upload.from_other_request)
            })
        });
    let own_referenced = !rep_referenced
        && intake::reused_own_identity_documents(&mut conn, lead_id, crate::app_time::today())
            .await?
            .iter()
            .any(|doc| doc.document_id == document_id);
    if !rep_referenced && !own_referenced {
        return Ok(None);
    }
    sqlx::query(
        r#"SELECT d.storage_key, d.mime_type
           FROM documents d
           WHERE d.id = $1
             AND d.status = 'active'
             AND d.file_deleted_at IS NULL
             AND NOT d.is_medical"#,
    )
    .bind(document_id)
    .fetch_optional(&mut *conn)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::mrz;

    #[test]
    fn the_answer_names_the_forms_fields_and_keeps_the_holder_apart() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        // The specimen of ICAO Doc 9303 part 4 (state "Utopia").
        let zone = "P<UTOERIKSSON<<ANNA<MARIA<<<<<<<<<<<<<<<<<<<\nL898902C36UTO7408122F1204159ZE184226B<<<<<10";
        let found = mrz::read(zone, today);
        let answer = recognition_json(found.as_ref());
        assert_eq!(answer["status"], "verified");
        assert_eq!(answer["format"], "TD3");
        assert_eq!(answer["document"]["id_document_type"], "passport");
        assert_eq!(answer["document"]["id_document_number"], "L898902C3");
        assert_eq!(answer["document"]["id_valid_until"], "2012-04-15");
        // "Utopia" is no state: the country stays empty.
        assert_eq!(answer["document"]["id_issuing_country"], Value::Null);
        assert_eq!(answer["holder"]["last_name"], "Eriksson");
        assert_eq!(answer["holder"]["first_name"], "Anna Maria");
        assert_eq!(answer["holder"]["date_of_birth"], "1974-08-12");
        assert_eq!(answer["holder"]["legal_sex"], "female");
        assert_eq!(answer["checks"]["composite"], true);
        // The printed part was not read here.
        assert_eq!(answer["document"]["id_issued_on"], Value::Null);
        assert_eq!(answer["visual"]["issued_on_confirmed"], false);

        let misread = zone.replace("1204159", "1304159");
        let answer = recognition_json(mrz::read(&misread, today).as_ref());
        assert_eq!(answer["status"], "unverified");
        assert_eq!(answer["checks"]["valid_until"], false);

        assert_eq!(recognition_json(None), json!({ "status": "not_found" }));
    }
}
