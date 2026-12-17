use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Extension, Multipart, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get},
};
use serde::Deserialize;
use sqlx::Row;
use uuid::Uuid;

use gmed_doc_engine::file_scan::{FileScanOutcome, scan_upload_bytes};
use gmed_doc_engine::file_sniff::{upload_refusal, validate_upload_magic_bytes};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_ops_core::access;
use gmed_server_core::{
    audit, auth::middleware::AuthUser, config::is_production_env_from_process, state::AppState,
};

pub struct ProviderDocumentPersistInput<'a> {
    pub patient_id: Option<Uuid>,
    pub auto_name: &'a str,
    pub original_filename: &'a str,
    pub is_medical: bool,
    pub mime_type: &'a str,
    pub provider_name: &'a str,
    pub notes: Option<&'a str>,
    pub uploaded_by: Uuid,
}

pub trait ProviderDocumentsDeps: Clone + Send + Sync + 'static {
    type DocumentScope: Send + Sync;

    fn max_file_size(&self) -> usize;

    fn load_assignment_set(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Self::DocumentScope, axum::response::Response>> + Send;

    fn caller_can_view_document(
        &self,
        state: &AppState,
        auth: &AuthUser,
        document_id: Uuid,
        assignments: &Self::DocumentScope,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn has_patient_edit_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn persist_provider_document(
        &self,
        state: &AppState,
        data: &[u8],
        input: &ProviderDocumentPersistInput<'_>,
    ) -> impl std::future::Future<
        Output = Result<(Uuid, i64, String, String), axum::response::Response>,
    > + Send;

    fn remove_document_blob(
        &self,
        storage_key: &str,
    ) -> impl std::future::Future<Output = ()> + Send;
}

pub fn router_with_deps<D: ProviderDocumentsDeps>(deps: D) -> Router<AppState> {
    let max_body = deps.max_file_size() + 1024 * 1024;
    let list_deps = deps.clone();
    let upload_deps = deps.clone();
    let unlink_deps = deps;
    Router::new()
        .route(
            "/providers/{provider_id}/documents",
            get(move |state, auth, path, query| {
                list_provider_documents(state, auth, path, query, list_deps.clone())
            })
            .post(move |state, auth, path, multipart| {
                upload_provider_document(state, auth, path, multipart, upload_deps.clone())
            }),
        )
        .route(
            "/providers/{provider_id}/documents/{document_id}",
            delete(move |state, auth, path| {
                unlink_provider_document(state, auth, path, unlink_deps.clone())
            }),
        )
        .layer(DefaultBodyLimit::max(max_body))
}

#[derive(Deserialize)]
struct ProviderDocumentQuery {
    patient_id: Option<Uuid>,
    q: Option<String>,
    general_only: Option<bool>,
}

/// The document belongs to a record besides this provider, so taking it off the
/// provider does not leave the file without any place it is found at.
const KEPT_ELSEWHERE_SQL: &str = r#"(document.patient_id IS NOT NULL OR document.lead_id IS NOT NULL
                   OR document.order_id IS NOT NULL OR document.appointment_id IS NOT NULL
                   OR EXISTS (SELECT 1 FROM provider_document_links other
                              WHERE other.document_id = document.id
                                AND other.provider_id <> link.provider_id))"#;

async fn list_provider_documents<D: ProviderDocumentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
    Query(query): Query<ProviderDocumentQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_provider_document_view_role(&auth) {
        return response;
    }
    if let Err(response) =
        crate::providers::ensure_provider_access(&state, &auth, provider_id, false).await
    {
        return response;
    }
    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("%{value}%"));
    let sql = format!(
        r#"SELECT document.id, document.patient_id, document.auto_name,
                  document.original_filename, document.art, document.category,
                  document.status, document.visibility, document.is_medical,
                  document.mime_type, document.file_size, document.document_date,
                  document.notes, document.created_at, document.updated_at,
                  uploader.name AS uploaded_by_name,
                  (document.patient_id IS NOT NULL OR document.lead_id IS NOT NULL
                   OR document.order_id IS NOT NULL OR document.appointment_id IS NOT NULL
                   OR document.is_medical) AS record_bound,
                  NULLIF(BTRIM(CONCAT_WS(' ', patient.first_name, patient.last_name)), '') AS patient_name,
                  patient.patient_id AS patient_number,
                  {KEPT_ELSEWHERE_SQL} AS can_unlink
           FROM provider_document_links link
           JOIN documents document ON document.id = link.document_id
           JOIN users uploader ON uploader.id = document.uploaded_by
           LEFT JOIN patients patient ON patient.id = document.patient_id
           WHERE link.provider_id = $1
             AND document.file_deleted_at IS NULL
             AND (NOT $4 OR (document.patient_id IS NULL AND document.lead_id IS NULL
                  AND document.order_id IS NULL AND document.appointment_id IS NULL
                  AND NOT document.is_medical AND document.art = 'provider_document'))
             AND ($2::uuid IS NULL OR document.patient_id = $2)
             AND ($3::text IS NULL
                  OR document.auto_name ILIKE $3
                  OR COALESCE(document.original_filename, '') ILIKE $3
                  OR COALESCE(patient.patient_id, '') ILIKE $3
                  OR CONCAT_WS(' ', patient.first_name, patient.last_name) ILIKE $3)
           ORDER BY document.created_at DESC"#
    );
    let rows = match sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(provider_id)
        .bind(query.patient_id)
        .bind(search)
        .bind(query.general_only.unwrap_or(false))
        .fetch_all(&state.db)
        .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, provider_id = %provider_id, "list provider documents");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load provider documents",
            );
        }
    };
    let assignments = match deps.load_assignment_set(&state, &auth).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut visible_rows = Vec::with_capacity(rows.len());
    for row in rows {
        let Ok(document_id) = row.try_get::<Uuid, _>("id") else {
            continue;
        };
        let record_bound = row.try_get::<bool, _>("record_bound").unwrap_or(true);
        if record_bound {
            match deps
                .caller_can_view_document(&state, &auth, document_id, &assignments)
                .await
            {
                Ok(true) => {}
                Ok(false) => continue,
                Err(response) => return response,
            }
        } else if auth.role != Role::Ceo {
            match access::resolve_explicit_resource_access(
                &state.db,
                auth.user_id,
                auth.role,
                gmed_domain::access::resource_access::ResourceAccessRequest {
                    resource_type: gmed_domain::access::resource_access::ResourceType::Document,
                    resource_id: document_id,
                    capability: gmed_domain::access::resource_access::AccessCapability::View,
                    is_medical: false,
                },
            )
            .await
            {
                Ok(
                    gmed_domain::access::resource_access::ResourceAccessDecision::Deny(_)
                    | gmed_domain::access::resource_access::ResourceAccessDecision::DenySystemBoundary,
                ) => continue,
                Ok(_) => {}
                Err(error) => {
                    tracing::error!(error = %error, document_id = %document_id, "resolve provider document ACL");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load provider documents",
                    );
                }
            }
        }
        visible_rows.push(row);
    }
    let rows = visible_rows;
    Json(rows.iter().filter_map(|row| Some(serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").ok()?,
        "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
        "patient_name": row.try_get::<Option<String>, _>("patient_name").unwrap_or_default(),
        "patient_number": row.try_get::<Option<String>, _>("patient_number").unwrap_or_default(),
        "auto_name": row.try_get::<String, _>("auto_name").ok()?,
        "original_filename": row.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
        "art": row.try_get::<String, _>("art").unwrap_or_default(),
        "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "visibility": row.try_get::<String, _>("visibility").unwrap_or_default(),
        "is_medical": row.try_get::<bool, _>("is_medical").unwrap_or(false),
        "mime_type": row.try_get::<Option<String>, _>("mime_type").unwrap_or_default(),
        "file_size": row.try_get::<Option<i64>, _>("file_size").unwrap_or_default(),
        "document_date": row.try_get::<Option<chrono::NaiveDate>, _>("document_date").unwrap_or_default().map(|value| value.to_string()),
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        "uploaded_by_name": row.try_get::<String, _>("uploaded_by_name").unwrap_or_default(),
        "can_unlink": row.try_get::<bool, _>("can_unlink").unwrap_or(false),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").ok()?.to_rfc3339(),
        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").ok()?.to_rfc3339(),
    }))).collect::<Vec<_>>()).into_response()
}

async fn upload_provider_document<D: ProviderDocumentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
    mut multipart: Multipart,
    deps: D,
) -> axum::response::Response {
    let max_file_size = deps.max_file_size();
    if let Err(response) = require_provider_document_upload_role(&auth) {
        return response;
    }
    if let Err(response) =
        crate::providers::ensure_provider_access(&state, &auth, provider_id, true).await
    {
        return response;
    }
    let (provider_name, is_hotel) = match sqlx::query_as::<_, (String, bool)>(
        "SELECT provider.name, provider.provider_type = 'non_medical' AND EXISTS (
            SELECT 1 FROM provider_taxonomy_assignments assignment
            JOIN provider_taxonomy_nodes taxonomy ON taxonomy.id = assignment.taxonomy_node_id
            WHERE assignment.provider_id = provider.id AND taxonomy.code = 'nonmedical_hotels'
         ) AS is_hotel FROM providers provider WHERE provider.id = $1",
    )
    .bind(provider_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Provider not found"),
        Err(error) => {
            tracing::error!(error = %error, provider_id = %provider_id, "load provider for document upload");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let mut file: Option<(String, String, Vec<u8>)> = None;
    let mut patient_id: Option<Uuid> = None;
    let mut title: Option<String> = None;
    let mut notes: Option<String> = None;
    let mut is_medical = false;
    while let Ok(Some(field)) = multipart.next_field().await {
        match field.name().unwrap_or("") {
            "file" => {
                let name = field.file_name().unwrap_or("document").trim().to_string();
                let mime = field
                    .content_type()
                    .unwrap_or("application/octet-stream")
                    .to_string();
                let bytes = match field.bytes().await {
                    Ok(value) if !value.is_empty() && value.len() <= max_file_size => {
                        value.to_vec()
                    }
                    Ok(value) if value.len() > max_file_size => {
                        return err(StatusCode::PAYLOAD_TOO_LARGE, "File too large");
                    }
                    _ => return err(StatusCode::BAD_REQUEST, "Failed to read file"),
                };
                file = Some((name, mime, bytes));
            }
            "patient_id" => {
                patient_id = field
                    .text()
                    .await
                    .ok()
                    .and_then(|value| Uuid::parse_str(value.trim()).ok());
            }
            "title" => title = normalized(field.text().await.ok(), 255),
            "notes" => notes = normalized(field.text().await.ok(), 4_000),
            "is_medical" => {
                is_medical = field
                    .text()
                    .await
                    .ok()
                    .is_some_and(|value| matches!(value.trim(), "true" | "1"));
            }
            _ => {}
        }
    }
    let Some((file_name, claimed_mime, data)) = file else {
        return err(StatusCode::BAD_REQUEST, "No file uploaded");
    };
    if !provider_document_upload_scope_allowed(auth.role, is_hotel, patient_id, is_medical) {
        return err(
            StatusCode::FORBIDDEN,
            if auth.role == Role::ItAdmin {
                "IT Admin can upload general provider documents only"
            } else {
                "Concierge can upload general hotel documents only"
            },
        );
    }
    if is_medical && !auth.can(Capability::PatientsMedicalEdit) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if is_medical && patient_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "patient_id is required for a medical document",
        );
    }
    if let Some(patient_id) = patient_id {
        let exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
                .bind(patient_id)
                .fetch_one(&state.db)
                .await
                .unwrap_or(false);
        if !exists {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Patient not found");
        }
        match deps.has_patient_access(&state, &auth, patient_id).await {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(response) => return response,
        }
        match deps
            .has_patient_edit_access(&state, &auth, patient_id)
            .await
        {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(response) => return response,
        }
    }
    let mime_type = match validate_upload_magic_bytes(Some(&file_name), Some(&claimed_mime), &data)
    {
        Ok(Some(value)) => value,
        Ok(None) => claimed_mime,
        Err(message) => return upload_refusal(message),
    };
    match scan_upload_bytes(Some(&file_name), &data, is_production_env_from_process()).await {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(
                size_bytes = data.len(),
                "virus scanner unavailable; provider document scan skipped"
            )
        }
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    }
    let auto_name = title.unwrap_or_else(|| file_name.clone());
    let input = ProviderDocumentPersistInput {
        patient_id,
        auto_name: &auto_name,
        original_filename: &file_name,
        is_medical,
        mime_type: &mime_type,
        provider_name: &provider_name,
        notes: notes.as_deref(),
        uploaded_by: auth.user_id,
    };
    let (document_id, _, _, storage_key) =
        match deps.persist_provider_document(&state, &data, &input).await {
            Ok(value) => value,
            Err(response) => return response,
        };
    if let Err(error) = sqlx::query(
        "INSERT INTO provider_document_links (provider_id, document_id, linked_by) VALUES ($1, $2, $3)",
    )
    .bind(provider_id)
    .bind(document_id)
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    {
        tracing::error!(error = %error, provider_id = %provider_id, document_id = %document_id, "link provider document");
        let _ = sqlx::query("DELETE FROM documents WHERE id = $1").bind(document_id).execute(&state.db).await;
        deps.remove_document_blob(&storage_key).await;
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to link document");
    }
    state.audit_sender.try_send(audit::domain_event(
        "upload_provider_document",
        Some(auth.user_id),
        "document",
        Some(document_id),
        serde_json::json!({
            "provider_id": provider_id,
            "patient_id": patient_id,
            "is_medical": is_medical,
        }),
    ));
    (
        StatusCode::CREATED,
        Json(serde_json::json!({ "id": document_id, "provider_id": provider_id, "patient_id": patient_id })),
    )
        .into_response()
}

/// Takes a document off the provider. The document itself stays with its
/// patient, order or other provider; deleting the file is a separate action.
async fn unlink_provider_document<D: ProviderDocumentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, document_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_provider_document_view_role(&auth) {
        return response;
    }
    if let Err(response) = require_provider_document_upload_role(&auth) {
        return response;
    }
    if let Err(response) =
        crate::providers::ensure_provider_access(&state, &auth, provider_id, true).await
    {
        return response;
    }
    let assignments = match deps.load_assignment_set(&state, &auth).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    match deps
        .caller_can_view_document(&state, &auth, document_id, &assignments)
        .await
    {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(response) => return response,
    }
    match unlink_in_transaction(&state, auth.user_id, provider_id, document_id).await {
        Ok(Unlinked::Done) => StatusCode::NO_CONTENT.into_response(),
        Ok(Unlinked::NotLinked) => err(StatusCode::NOT_FOUND, "Document not found"),
        Ok(Unlinked::OnlyPlace) => err(StatusCode::CONFLICT, "provider_document_only_link"),
        Err(error) => {
            tracing::error!(error = %error, provider_id = %provider_id, document_id = %document_id, "unlink provider document");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to unlink document",
            )
        }
    }
}

enum Unlinked {
    Done,
    NotLinked,
    OnlyPlace,
}

async fn unlink_in_transaction(
    state: &AppState,
    user_id: Uuid,
    provider_id: Uuid,
    document_id: Uuid,
) -> Result<Unlinked, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    // The document row is the lock: two providers unlinking at once must not
    // both see the other's link as the one that stays.
    sqlx::query("SELECT id FROM documents WHERE id = $1 FOR UPDATE")
        .bind(document_id)
        .fetch_optional(&mut *tx)
        .await?;
    let sql = format!(
        r#"SELECT {KEPT_ELSEWHERE_SQL}
           FROM provider_document_links link
           JOIN documents document ON document.id = link.document_id
           WHERE link.provider_id = $1 AND link.document_id = $2
             AND document.file_deleted_at IS NULL"#
    );
    let kept_elsewhere = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(sql))
        .bind(provider_id)
        .bind(document_id)
        .fetch_optional(&mut *tx)
        .await?;
    match kept_elsewhere {
        None => return Ok(Unlinked::NotLinked),
        Some(false) => return Ok(Unlinked::OnlyPlace),
        Some(true) => {}
    }
    sqlx::query("DELETE FROM provider_document_links WHERE provider_id = $1 AND document_id = $2")
        .bind(provider_id)
        .bind(document_id)
        .execute(&mut *tx)
        .await?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "unlink_provider_document",
            Some(user_id),
            "document",
            Some(document_id),
            serde_json::json!({ "provider_id": provider_id }),
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(Unlinked::Done)
}

fn normalized(value: Option<String>, max: usize) -> Option<String> {
    value
        .map(|value| value.trim().chars().take(max).collect::<String>())
        .filter(|value| !value.is_empty())
}

#[allow(clippy::result_large_err)]
fn require_provider_document_view_role(auth: &AuthUser) -> Result<(), axum::response::Response> {
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::Concierge,
        Role::Billing,
        Role::PatientManager,
        Role::Sales,
    ])
}

#[allow(clippy::result_large_err)]
fn require_provider_document_upload_role(auth: &AuthUser) -> Result<(), axum::response::Response> {
    auth.require_capability(Capability::ProvidersEdit)
}

fn provider_document_upload_scope_allowed(
    role: Role,
    is_hotel: bool,
    patient_id: Option<Uuid>,
    is_medical: bool,
) -> bool {
    match role {
        Role::Concierge => is_hotel && patient_id.is_none() && !is_medical,
        Role::ItAdmin => false,
        _ => true,
    }
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": message }))).into_response()
}

#[cfg(test)]
mod hotel_access_tests {
    use super::*;

    #[test]
    fn concierge_uploads_only_general_hotel_documents() {
        assert!(provider_document_upload_scope_allowed(
            Role::Concierge,
            true,
            None,
            false
        ));
        for (hotel, patient, medical) in [
            (false, None, false),
            (true, Some(Uuid::nil()), false),
            (true, None, true),
            (true, Some(Uuid::nil()), true),
        ] {
            assert!(!provider_document_upload_scope_allowed(
                Role::Concierge,
                hotel,
                patient,
                medical
            ));
        }
        assert!(provider_document_upload_scope_allowed(
            Role::PatientManager,
            false,
            Some(Uuid::nil()),
            true
        ));
        for (hotel, patient, medical) in [
            (false, None, false),
            (true, None, false),
            (false, Some(Uuid::nil()), false),
            (false, None, true),
        ] {
            assert!(!provider_document_upload_scope_allowed(
                Role::ItAdmin,
                hotel,
                patient,
                medical
            ));
        }
    }
}
