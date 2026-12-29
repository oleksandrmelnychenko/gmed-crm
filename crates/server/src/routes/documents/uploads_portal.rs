use super::*;

pub(super) fn document_attachment_response(
    mime_type: &str,
    disposition: String,
    data: Vec<u8>,
) -> axum::response::Response {
    match axum::response::Response::builder()
        .header("content-type", mime_type)
        .header("content-disposition", disposition)
        .header("cache-control", "private, no-store, max-age=0")
        .header("pragma", "no-cache")
        .body(Body::from(data))
    {
        Ok(response) => response.into_response(),
        Err(error) => {
            tracing::error!(%error, "build document download response");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build download response",
            )
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ConciergeReceiptAccessContext {
    pub(super) patient_id: Uuid,
    pub(super) service_assigned_concierge_id: Option<Uuid>,
    pub(super) task_assigned_to: Option<Uuid>,
    pub(super) task_assigned_by: Option<Uuid>,
    pub(super) linked_active_external_invoice: bool,
}

pub(super) fn concierge_receipt_access_allowed(
    auth: &AuthUser,
    context: ConciergeReceiptAccessContext,
    assignment_set: &DocumentPatientScope,
) -> bool {
    if matches!(auth.role, Role::Ceo | Role::Billing | Role::CeoAssistant) {
        return true;
    }
    if auth.role == Role::Concierge && context.service_assigned_concierge_id == Some(auth.user_id) {
        return true;
    }
    if context.task_assigned_to == Some(auth.user_id)
        || context.task_assigned_by == Some(auth.user_id)
    {
        return true;
    }
    auth.role == Role::PatientManager
        && context.linked_active_external_invoice
        && assignment_set.contains(&context.patient_id)
}

pub(super) async fn concierge_expense_receipt_access(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
    assignment_set: &DocumentPatientScope,
) -> Result<Option<bool>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT submission.patient_id,
                  service.assigned_concierge_id AS service_assigned_concierge_id,
                  task.assigned_to AS task_assigned_to,
                  task.assigned_by AS task_assigned_by,
                  EXISTS (
                      SELECT 1
                      FROM external_invoices ei
                      WHERE ei.source_document_id = submission.receipt_document_id
                        AND ei.status <> 'cancelled'
                  ) AS linked_active_external_invoice
           FROM concierge_expense_submissions submission
           LEFT JOIN tasks task ON task.id = submission.task_id
           LEFT JOIN concierge_services service
             ON service.id = COALESCE(submission.concierge_service_id, task.concierge_service_id)
           WHERE submission.receipt_document_id = $1"#,
    )
    .bind(document_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, document_id = %document_id, "validate Concierge receipt document access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate document access",
        )
    })?;

    Ok(row.map(|row| {
        let context = ConciergeReceiptAccessContext {
            patient_id: row.try_get("patient_id").unwrap_or_default(),
            service_assigned_concierge_id: row
                .try_get("service_assigned_concierge_id")
                .unwrap_or_default(),
            task_assigned_to: row.try_get("task_assigned_to").unwrap_or_default(),
            task_assigned_by: row.try_get("task_assigned_by").unwrap_or_default(),
            linked_active_external_invoice: row
                .try_get("linked_active_external_invoice")
                .unwrap_or(false),
        };
        concierge_receipt_access_allowed(auth, context, assignment_set)
    }))
}

pub(super) async fn staff_document_download_allowed(
    state: &AppState,
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    assignment_set: &DocumentPatientScope,
) -> Result<bool, axum::response::Response> {
    let document_id = row.try_get::<Uuid, _>("id").map_err(|error| {
        tracing::error!(error = %error, "decode document id for download ACL");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate document access",
        )
    })?;
    let receipt_access =
        concierge_expense_receipt_access(state, auth, document_id, assignment_set).await?;
    let baseline_view =
        receipt_access.unwrap_or_else(|| can_view_document_row(auth, row, assignment_set));
    for capability in [AccessCapability::View, AccessCapability::Download] {
        if !document_row_capability_allowed(state, auth, row, capability, baseline_view).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) async fn derived_document_source_ids(
    state: &AppState,
    document_id: Uuid,
) -> Result<Vec<Uuid>, axum::response::Response> {
    sqlx::query_scalar::<_, Uuid>(
        r#"WITH RECURSIVE sources(id, depth) AS (
               SELECT $1::uuid, 0
               UNION
               SELECT source.id, sources.depth + 1
               FROM sources
               JOIN documents derived ON derived.id = sources.id
               CROSS JOIN LATERAL (
                   SELECT translation.document_id AS id
                   FROM document_translations translation
                   JOIN documents translated
                     ON translated.id = translation.translated_document_id
                   WHERE COALESCE(translated.version_root_document_id, translated.id)
                         = COALESCE(derived.version_root_document_id, derived.id)
                   UNION ALL
                   SELECT request.source_document_id
                   FROM document_signature_requests request
                   WHERE request.result_document_id = derived.id
                     AND (request.is_package
                          OR EXISTS (SELECT 1 FROM document_signature_members member
                                     WHERE member.request_id = request.id))
                   UNION ALL
                   SELECT member.document_id
                   FROM document_signature_members member
                   JOIN document_signature_requests request ON request.id = member.request_id
                   WHERE request.result_document_id = derived.id
                      OR member.result_document_id = derived.id
               ) source
               WHERE sources.depth < 8
           )
           SELECT DISTINCT id FROM sources WHERE id <> $1"#,
    )
    .bind(document_id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, document_id = %document_id, "load source documents of a derived document");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate document access",
        )
    })
}

pub(super) async fn require_source_documents_downloadable(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
    assignment_set: &DocumentPatientScope,
) -> Result<(), axum::response::Response> {
    for source_id in derived_document_source_ids(state, document_id).await? {
        let Some(source_row) = fetch_document_row(state, source_id, auth.user_id).await? else {
            continue;
        };
        if !staff_document_download_allowed(state, auth, &source_row, assignment_set).await? {
            return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
        }
    }
    Ok(())
}

pub(super) async fn require_document_export_access(
    state: &AppState,
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
) -> Result<(), axum::response::Response> {
    let assignment_set = load_assignment_set(state, auth).await?;
    if !staff_document_download_allowed(state, auth, row, &assignment_set).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    let document_id = row.try_get::<Uuid, _>("id").map_err(|error| {
        tracing::error!(error = %error, "decode document id for export ACL");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate document access",
        )
    })?;
    require_source_documents_downloadable(state, auth, document_id, &assignment_set).await
}

pub(crate) struct StaffDocumentCopy {
    pub(crate) row: sqlx::postgres::PgRow,
    pub(crate) data: Vec<u8>,
    pub(crate) mime_type: String,
    pub(crate) filename: String,
}

pub(crate) async fn load_staff_document_copy(
    state: &AppState,
    auth: &AuthUser,
    id: Uuid,
) -> Result<StaffDocumentCopy, axum::response::Response> {
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
        Role::Billing,
        Role::Sales,
    ])?;

    let (assignment_set, row) = tokio::try_join!(
        load_assignment_set(state, auth),
        fetch_document_row(state, id, auth.user_id),
    )?;
    let row = row.ok_or_else(|| err(StatusCode::NOT_FOUND, "Document not found"))?;
    if auth.role == Role::Sales {
        let lead_id = row
            .try_get::<Option<Uuid>, _>("lead_id")
            .unwrap_or_default();
        let doc_status = row.try_get::<String, _>("status").unwrap_or_default();
        let doc_art = row
            .try_get::<Option<String>, _>("art")
            .unwrap_or_default()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let doc_category = row
            .try_get::<Option<String>, _>("category")
            .unwrap_or_default();
        let allowed_identity_scan =
            is_identity_document_classification(&doc_art, doc_category.as_deref())
                && !matches!(
                    doc_art.as_str(),
                    "payer_identity"
                        | "payer_funds_proof"
                        | "lead_funds_proof"
                        | "enhanced_due_diligence"
                );
        if lead_id.is_none()
            || doc_status == "archived"
            || is_consent_document_row(&row)
            || is_gwg_statement_row(&row)
            || is_aml_paper(&row)
            || !allowed_identity_scan
        {
            return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
        }
    }

    if !staff_document_download_allowed(state, auth, &row, &assignment_set).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    require_source_documents_downloadable(state, auth, id, &assignment_set).await?;

    let Some(storage_key) = row
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default()
    else {
        if row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("file_deleted_at")
            .unwrap_or_default()
            .is_some()
        {
            return Err(err(StatusCode::GONE, "Document file was deleted"));
        }
        return Err(err(StatusCode::NOT_FOUND, "Document file is not stored"));
    };
    let mime_type = row
        .try_get::<Option<String>, _>("mime_type")
        .unwrap_or_default()
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let auto_name = row
        .try_get::<String, _>("auto_name")
        .unwrap_or_else(|_| "document".to_string());
    let filename = row
        .try_get::<Option<String>, _>("original_filename")
        .unwrap_or_default()
        .unwrap_or_else(|| auto_name.clone());

    let data = match read_document_storage_bytes(
        id,
        storage_key.as_str(),
        Some(mime_type.as_str()),
        Some(filename.as_str()),
        Some(auto_name.as_str()),
    )
    .await
    {
        Ok(data) => data,
        Err(_) => {
            return Err(portal_upload_refusal(
                StatusCode::NOT_FOUND,
                "document_file_missing",
                "Document file not found on disk",
            ));
        }
    };

    let filename = display_document_file_name(&filename, &auto_name);
    Ok(StaffDocumentCopy {
        row,
        data,
        mime_type,
        filename,
    })
}

pub(super) async fn download_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    let StaffDocumentCopy {
        row,
        data,
        mime_type,
        filename,
    } = match load_staff_document_copy(&state, &auth, id).await {
        Ok(copy) => copy,
        Err(response) => return response,
    };
    let disposition = crate::content_disposition::attachment(&filename);

    let event = audit::domain_event(
        "download_document",
        Some(auth.user_id),
        "document",
        Some(id),
        json!({
            "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
            "lead_id": row.try_get::<Option<Uuid>, _>("lead_id").unwrap_or_default()
                .or(row.try_get::<Option<Uuid>, _>("upload_lead_id").unwrap_or_default()),
            "downloaded_by": "staff",
        }),
    );
    let recorded = async {
        let mut conn = state.db.acquire().await?;
        audit::write_in_transaction(&mut conn, &event).await
    }
    .await;
    if let Err(error) = recorded {
        tracing::error!(%error, document_id = %id, "record document download");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record the download",
        );
    }

    document_attachment_response(&mime_type, disposition, data)
}

pub(super) async fn list_my_uploaded_documents(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match sqlx::query(
        r#"SELECT d.id, d.document_number, d.patient_id, d.order_id, d.appointment_id,
                  d.auto_name, d.original_filename, d.art, d.category, d.status, d.visibility,
                  d.is_medical, d.mime_type, d.file_size, d.klinik, d.ursprung,
                  d.created_at, d.updated_at,
                  o.order_number, a.title AS appointment_title
           FROM documents d
           LEFT JOIN orders o ON o.id = d.order_id
           -- The title of a planned visit stays out until the plan is
           -- released to the patient (owner decision 2026-11-02).
           LEFT JOIN appointments a ON a.id = d.appointment_id
                                   AND a.portal_released_at IS NOT NULL
           WHERE d.patient_id = $1
             AND d.uploaded_by = $2
             AND d.ursprung = 'patient_portal'
             AND portal_item_visible(d.patient_id, 'document', d.id::text)
           ORDER BY d.created_at DESC"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| {
                    json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                        "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
                        "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                        "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
                        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                        "appointment_title": row.try_get::<Option<String>, _>("appointment_title").unwrap_or_default(),
                        "auto_name": row.try_get::<String, _>("auto_name").unwrap_or_default(),
                        "original_filename": display_original_filename(
                            row.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
                            &row.try_get::<String, _>("auto_name").unwrap_or_default(),
                        ),
                        "art": row.try_get::<String, _>("art").unwrap_or_default(),
                        "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
                        "status": row.try_get::<String, _>("status").unwrap_or_default(),
                        "visibility": row.try_get::<String, _>("visibility").unwrap_or_default(),
                        "is_medical": row.try_get::<bool, _>("is_medical").unwrap_or(false),
                        "mime_type": row.try_get::<Option<String>, _>("mime_type").unwrap_or_default(),
                        "file_size": row.try_get::<Option<i64>, _>("file_size").unwrap_or_default(),
                        "klinik": row.try_get::<Option<String>, _>("klinik").unwrap_or_default(),
                        "ursprung": row.try_get::<Option<String>, _>("ursprung").unwrap_or_default(),
                        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list my uploaded documents");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient uploads",
            )
        }
    }
}

pub(super) async fn download_my_uploaded_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let row = match sqlx::query(
        r#"SELECT auto_name, original_filename, mime_type, storage_key, file_deleted_at
           FROM documents
           WHERE id = $1
             AND patient_id = $2
             AND uploaded_by = $3
             AND ursprung = 'patient_portal'
             AND portal_item_visible(patient_id, 'document', id::text)"#,
    )
    .bind(id)
    .bind(patient_id)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Uploaded document not found"),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, document_id = %id, "load my uploaded document");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load uploaded document",
            );
        }
    };

    let Some(storage_key) = row
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default()
    else {
        if row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("file_deleted_at")
            .unwrap_or_default()
            .is_some()
        {
            return err(StatusCode::GONE, "Document file was deleted");
        }
        return err(StatusCode::NOT_FOUND, "Document file is not stored");
    };

    let mime_type = row
        .try_get::<Option<String>, _>("mime_type")
        .unwrap_or_default()
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let auto_name = row
        .try_get::<String, _>("auto_name")
        .unwrap_or_else(|_| "document".to_string());
    let filename = row
        .try_get::<Option<String>, _>("original_filename")
        .unwrap_or_default()
        .unwrap_or_else(|| auto_name.clone());

    let data = match read_document_storage_bytes(
        id,
        storage_key.as_str(),
        Some(mime_type.as_str()),
        Some(filename.as_str()),
        Some(auto_name.as_str()),
    )
    .await
    {
        Ok(data) => data,
        Err(_) => {
            return portal_upload_refusal(
                StatusCode::NOT_FOUND,
                "document_file_missing",
                "Document file not found on disk",
            );
        }
    };

    let disposition = crate::content_disposition::attachment(&filename);

    state.audit_sender.try_send(audit::domain_event(
        "download_document",
        Some(auth.user_id),
        "document",
        Some(id),
        json!({
            "patient_id": patient_id,
            "downloaded_by": "patient",
        }),
    ));

    document_attachment_response(&mime_type, disposition, data)
}

pub(super) fn portal_upload_refusal(
    status: StatusCode,
    code: &str,
    message: &str,
) -> axum::response::Response {
    (status, Json(json!({ "error": code, "message": message }))).into_response()
}

pub(super) async fn parse_portal_optional_uuid_field(
    field: axum::extract::multipart::Field<'_>,
) -> Result<Option<Uuid>, axum::response::Response> {
    match field.text().await {
        Ok(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
                Ok(None)
            } else {
                Uuid::parse_str(trimmed)
                    .map(Some)
                    .map_err(|_| err(StatusCode::BAD_REQUEST, "Invalid UUID field"))
            }
        }
        Err(_) => Err(err(StatusCode::BAD_REQUEST, "Invalid multipart field")),
    }
}

pub(super) async fn upload_my_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    mut multipart: Multipart,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut file_data: Option<Vec<u8>> = None;
    let mut file_name: Option<String> = None;
    let mut mime_type = String::from("application/octet-stream");
    let mut order_id: Option<Uuid> = None;
    let mut invoice_id: Option<Uuid> = None;
    let mut appointment_id: Option<Uuid> = None;
    let mut auto_name = String::new();
    let mut upload_kind = String::from("general");
    let mut notes: Option<String> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "file" => {
                file_name = field.file_name().map(ToOwned::to_owned);
                if let Some(content_type) = field.content_type() {
                    mime_type = content_type.to_string();
                }
                match field.bytes().await {
                    Ok(bytes) => {
                        if bytes.len() > MAX_FILE_SIZE {
                            return crate::file_sniff::upload_too_large(MAX_FILE_SIZE);
                        }
                        file_data = Some(bytes.to_vec());
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "read patient portal multipart file");
                        return crate::file_sniff::upload_read_failure(&e, MAX_FILE_SIZE);
                    }
                }
            }
            "order_id" => {
                order_id = match parse_portal_optional_uuid_field(field).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "invoice_id" => {
                invoice_id = match parse_portal_optional_uuid_field(field).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "appointment_id" => {
                appointment_id = match parse_portal_optional_uuid_field(field).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                }
            }
            "auto_name" => auto_name = parse_text_field(field).await.unwrap_or_default(),
            "upload_kind" => {
                upload_kind = parse_text_field(field)
                    .await
                    .unwrap_or_else(|| "general".to_string())
            }
            "notes" => notes = parse_optional_text_field(field).await,
            _ => {}
        }
    }

    let data = match file_data {
        Some(data) if !data.is_empty() => data,
        _ => {
            return portal_upload_refusal(
                StatusCode::BAD_REQUEST,
                "portal_upload_no_file",
                "No file uploaded",
            );
        }
    };
    let file_name_check = file_name.clone();
    let mime_check = mime_type.clone();
    let (sniff_result, data) = match tokio::task::spawn_blocking(move || {
        let result = if !crate::file_sniff::is_portal_upload_type(file_name_check.as_deref(), &data)
        {
            Err(portal_upload_refusal(
                StatusCode::UNPROCESSABLE_ENTITY,
                "portal_upload_type_not_allowed",
                "This file type is not accepted in the portal",
            ))
        } else {
            match validate_upload_magic_bytes(
                file_name_check.as_deref(),
                Some(mime_check.as_str()),
                &data,
            ) {
                Ok(validated) => Ok(validated),
                Err(message) => Err(portal_upload_refusal(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "portal_upload_content_mismatch",
                    message,
                )),
            }
        };
        (result, data)
    })
    .await
    {
        Ok(result) => result,
        Err(error) => {
            tracing::error!(error = %error, "validate portal document upload task");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate file");
        }
    };
    match sniff_result {
        Ok(Some(validated_mime)) => mime_type = validated_mime,
        Ok(None) => {}
        Err(response) => return response,
    }
    match scan_upload_bytes(file_name.as_deref(), &data).await {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(filename = ?file_name, "virus scanner unavailable; patient portal document scan skipped");
        }
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    }
    let preset = match parse_patient_upload_preset(&upload_kind) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let validated_invoice = if let Some(inv_id) = invoice_id {
        let row = match sqlx::query(
            r#"SELECT id, order_id, invoice_number
               FROM invoices
               WHERE id = $1
                 AND patient_id = $2
                 AND released_at IS NOT NULL
                 AND portal_visible = true"#,
        )
        .bind(inv_id)
        .bind(patient_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(e) => {
                tracing::error!(error = %e, invoice_id = %inv_id, patient_id = %patient_id, "validate invoice for portal document upload");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate invoice",
                );
            }
        };
        let invoice_order_id = row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default();
        if order_id.is_some() && order_id != invoice_order_id {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invoice does not belong to the specified order",
            );
        }
        if order_id.is_none() {
            order_id = invoice_order_id;
        }
        let invoice_number = row
            .try_get::<Option<String>, _>("invoice_number")
            .unwrap_or_default()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        Some((inv_id, invoice_number))
    } else {
        None
    };
    let (patient_id, _lead_id, order_id, appointment_id) =
        match validate_document_context(&state, Some(patient_id), None, order_id, appointment_id)
            .await
        {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    if preset.kind == "payment_proof" && order_id.is_none() && validated_invoice.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Payment proof must be linked to an order or invoice",
        );
    }

    let auto_name_was_supplied = !auto_name.trim().is_empty();
    if !auto_name_was_supplied {
        auto_name = file_name
            .clone()
            .unwrap_or_else(|| preset.default_title.to_string());
    }
    if preset.kind == "payment_proof"
        && let Some((inv_id, invoice_number)) = validated_invoice.as_ref()
    {
        let inv_id_text = inv_id.to_string();
        let inv_num_lower = invoice_number.as_deref().map(str::to_ascii_lowercase);
        let matches_invoice = |text: &str| {
            let lower = text.to_ascii_lowercase();
            lower.contains(&inv_id_text)
                || inv_num_lower
                    .as_deref()
                    .is_some_and(|num| lower.contains(num))
        };
        let auto_name_mentions = auto_name_was_supplied && matches_invoice(&auto_name);
        let notes_mentions = notes.as_deref().is_some_and(matches_invoice);
        if !auto_name_mentions && !notes_mentions {
            let reference = invoice_number.as_deref().unwrap_or(&inv_id_text);
            notes = Some(match notes.take() {
                Some(existing) if !existing.trim().is_empty() => {
                    format!("{} · Invoice {reference}", existing.trim())
                }
                _ => format!("Invoice {reference}"),
            });
        }
    }

    let original_filename = file_name.unwrap_or_else(|| "document".to_string());
    let reads_date =
        document_date_is_readable(preset.art, Some(preset.category), "application/pdf");
    let date_from_file = document_date_is_readable(preset.art, Some(preset.category), &mime_type);
    let persist_input = NewStoredDocument {
        medical_specialty: None,
        document_id: None,
        document_number: None,
        patient_id,
        lead_id: None,
        order_id,
        appointment_id,
        auto_name: auto_name.trim(),
        original_filename: &original_filename,
        art: preset.art,
        category: Some(preset.category),
        status: "active",
        visibility: "internal",
        is_medical: preset.is_medical,
        mime_type: &mime_type,
        klinik: None,
        ursprung: Some("patient_portal"),
        notes: notes.as_deref(),
        document_direction: Some("incoming"),
        document_variant: Some("original"),
        document_language: None,
        access_category: Some(if preset.kind == "payment_proof" {
            "financial"
        } else {
            infer_document_access_category(
                Some(preset.category),
                preset.art,
                preset.is_medical,
                "internal",
            )
        }),
        document_date: (!reads_date).then(crate::app_time::today),
        source_person: Some("patient_portal"),
        source_institution: None,
        addressee_person: None,
        addressee_institution: Some("GMED"),
        financial_status: if preset.kind == "payment_proof" {
            Some("open")
        } else {
            None
        },
        payment_due_date: None,
        payment_date: None,
        payment_method: None,
        generated_template_id: None,
        generated_bindings: None,
        generated_manual_text: None,
        version_root_document_id: None,
        replaces_document_id: None,
        version_number: 1,
        uploaded_by: auth.user_id,
    };
    let (document_id, file_size, original_filename, storage_key) =
        match persist_document_file(&state, &data, &persist_input).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let auto_naming_queued = if auto_name_was_supplied {
        best_effort_extract_document_text_and_store(
            &state,
            document_id,
            Some(original_filename.as_str()),
            Some(mime_type.as_str()),
            storage_key.as_str(),
            auth.user_id,
        )
        .await;
        if date_from_file
            && let Err(response) = enqueue_document_auto_naming(
                &state,
                document_id,
                auto_name.trim(),
                auth.user_id,
                false,
            )
            .await
        {
            tracing::warn!(%document_id, status = %response.status(), "queue document date reading");
        }
        false
    } else {
        match enqueue_document_auto_naming(
            &state,
            document_id,
            auto_name.trim(),
            auth.user_id,
            true,
        )
        .await
        {
            Ok(()) => true,
            Err(response) => {
                tracing::warn!(
                    document_id = %document_id,
                    status = %response.status(),
                    "falling back to inline document text extraction"
                );
                best_effort_extract_document_text_and_store(
                    &state,
                    document_id,
                    Some(original_filename.as_str()),
                    Some(mime_type.as_str()),
                    storage_key.as_str(),
                    auth.user_id,
                )
                .await;
                false
            }
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "patient_portal_upload_document",
        Some(auth.user_id),
        "document",
        Some(document_id),
        json!({
            "patient_id": patient_id,
            "order_id": order_id,
            "invoice_id": validated_invoice.as_ref().map(|(id, _)| *id),
            "appointment_id": appointment_id,
            "upload_kind": preset.kind,
            "art": preset.art,
            "category": preset.category,
            "visibility": "internal",
        }),
    ));

    let patient_label = sqlx::query(
        r#"SELECT patient_id, trim(concat_ws(' ', first_name, last_name)) AS patient_name
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .map(|row| {
        let pid = row.try_get::<String, _>("patient_id").unwrap_or_default();
        let name = row.try_get::<String, _>("patient_name").unwrap_or_default();
        if pid.is_empty() {
            name
        } else if name.is_empty() {
            pid
        } else {
            format!("{pid} · {name}")
        }
    })
    .unwrap_or_else(|| "Patient".to_string());

    let notification_body = if preset.kind == "payment_proof" {
        format!(
            "{patient_label} uploaded a payment proof: {}.",
            auto_name.trim()
        )
    } else {
        format!(
            "{patient_label} uploaded a portal document: {}.",
            auto_name.trim()
        )
    };

    let notification_params = json!({
        "patient_label": patient_label,
        "document_name": auto_name.trim(),
        "payment_proof": preset.kind == "payment_proof",
    });
    let candidate_recipients: Result<Vec<Uuid>, sqlx::Error> = if preset.kind == "payment_proof" {
        sqlx::query_scalar(
            r#"SELECT DISTINCT target.user_id
               FROM (
                    SELECT pa.user_id
                    FROM patient_assignments pa
                    JOIN users u ON u.id = pa.user_id
                    WHERE pa.patient_id = $1
                      AND pa.revoked_at IS NULL
                      AND u.is_active = true
                      AND u.role IN ('patient_manager', 'ceo')
                    UNION
                    SELECT u.id AS user_id
                    FROM users u
                    WHERE u.is_active = true
                      AND u.role = 'billing'
               ) AS target"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await
    } else {
        sqlx::query_scalar(
            r#"SELECT DISTINCT pa.user_id
               FROM patient_assignments pa
               JOIN users u ON u.id = pa.user_id
               WHERE pa.patient_id = $1
                 AND pa.revoked_at IS NULL
                 AND u.is_active = true
                 AND u.role IN ('patient_manager', 'ceo')"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await
    };
    let notification_rows = match candidate_recipients {
        Ok(candidates) => {
            let retained = match patient_id {
                Some(patient_id) => {
                    access::retain_notification_recipients(
                        &state.db,
                        &candidates,
                        patient_id,
                        Some(document_id),
                    )
                    .await
                }
                None => Ok(candidates),
            };
            match retained {
                Ok(recipients) => {
                    sqlx::query(
                        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
                           SELECT recipient_id, 'patient_upload', $2, $3, 'document', $1, $4
                           FROM unnest($5::uuid[]) AS recipient_id
                           RETURNING id, user_id"#,
                    )
                    .bind(document_id)
                    .bind(if preset.kind == "payment_proof" {
                        "Patient payment proof uploaded"
                    } else {
                        "Patient portal upload received"
                    })
                    .bind(notification_body)
                    .bind(notification_params)
                    .bind(&recipients)
                    .fetch_all(&state.db)
                    .await
                }
                Err(error) => Err(error),
            }
        }
        Err(error) => Err(error),
    };

    if let Ok(notification_rows) = notification_rows {
        for notification_row in notification_rows {
            let notification_id = notification_row
                .try_get::<Uuid, _>("id")
                .unwrap_or_else(|_| Uuid::nil());
            let user_id = notification_row
                .try_get::<Uuid, _>("user_id")
                .unwrap_or_else(|_| Uuid::nil());
            if notification_id != Uuid::nil() && user_id != Uuid::nil() {
                crate::realtime::publish_notification_event(
                    &state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    json!({
                        "entity_type": "document",
                        "entity_id": document_id,
                    }),
                )
                .await;
            }
        }
    }

    let event_type = if preset.kind == "payment_proof" {
        "document.payment_proof_uploaded"
    } else {
        "document.uploaded"
    };
    crate::realtime::publish_document_event(
        &state,
        Some(auth.user_id),
        event_type,
        document_id,
        json!({
            "patient_id": patient_id,
            "order_id": order_id,
            "appointment_id": appointment_id,
            "upload_kind": preset.kind,
            "art": preset.art,
            "category": preset.category,
            "visibility": "internal",
            "status": "active",
        }),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(json!({
            "ok": true,
            "id": document_id,
            "patient_id": patient_id,
            "order_id": order_id,
            "appointment_id": appointment_id,
            "upload_kind": preset.kind,
            "original_filename": original_filename,
            "mime_type": mime_type,
            "file_size": file_size,
            "auto_naming_status": if auto_naming_queued {
                "queued"
            } else {
                "fallback_completed"
            },
        })),
    )
        .into_response()
}
