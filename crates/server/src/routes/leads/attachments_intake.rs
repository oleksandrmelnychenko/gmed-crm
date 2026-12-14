use super::*;

pub(super) const MAX_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;

pub(super) const MAX_BUNDLE_BYTES: usize = 512 * 1024;

pub(super) const MAX_ATTACHMENTS: usize = 20;

pub(crate) enum LeadAttachmentRefusal {
    UnsupportedFileType(String),
    FileRejected(String),
    ScanUnavailable,
}

impl LeadAttachmentRefusal {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedFileType(_) => "unsupported_file_type",
            Self::FileRejected(_) => "file_rejected",
            Self::ScanUnavailable => "file_scan_unavailable",
        }
    }

    pub(crate) fn into_response(self) -> axum::response::Response {
        let code = self.code();
        let (status, message) = match self {
            Self::UnsupportedFileType(message) | Self::FileRejected(message) => {
                (StatusCode::UNPROCESSABLE_ENTITY, message)
            }
            Self::ScanUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "The file could not be checked right now; please try again later".to_string(),
            ),
        };
        crate::routes::lead_portal_intake::coded(status, code, &message, json!({}))
    }
}

pub(crate) async fn check_lead_attachment(
    file_name: &str,
    content_type: Option<&str>,
    data: &[u8],
) -> Result<String, LeadAttachmentRefusal> {
    let canonical_mime = validate_upload_magic_bytes(Some(file_name), content_type, data)
        .map_err(|message| LeadAttachmentRefusal::UnsupportedFileType(message.to_string()))?
        .unwrap_or_else(|| "application/octet-stream".to_string());

    match scan_upload_bytes(Some(file_name), data).await {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(
                size_bytes = data.len(),
                "lead attachment malware scan skipped"
            );
        }
        Err(error) if error == crate::file_scan::MALWARE_FOUND => {
            tracing::warn!(
                size_bytes = data.len(),
                "lead attachment rejected by malware scan"
            );
            return Err(LeadAttachmentRefusal::FileRejected(error));
        }
        Err(error) => {
            tracing::error!(
                size_bytes = data.len(),
                error = %error,
                "lead attachment malware scan failed"
            );
            return Err(LeadAttachmentRefusal::ScanUnavailable);
        }
    }

    Ok(canonical_mime)
}

pub(crate) async fn validate_lead_attachment(
    file_name: &str,
    content_type: Option<&str>,
    data: &[u8],
) -> Result<String, axum::response::Response> {
    check_lead_attachment(file_name, content_type, data)
        .await
        .map_err(LeadAttachmentRefusal::into_response)
}

pub(crate) struct AttachmentImportSummary {
    pub imported: usize,
    pub refused: Vec<Value>,
}

impl AttachmentImportSummary {
    pub(super) fn payload(&self) -> Value {
        json!({ "imported": self.imported, "refused": self.refused })
    }
}

pub(super) async fn import_lead_attachments_internal(
    state: &AppState,
    lead_id: Uuid,
    uploaded_by: Uuid,
) -> Result<AttachmentImportSummary, axum::response::Response> {
    let lead_exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM leads WHERE id = $1)",
    )
    .bind(lead_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, lead_id = %lead_id, "check lead before attachment import");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if !lead_exists {
        return Err(err(StatusCode::NOT_FOUND, "Lead not found"));
    }

    let attachments = sqlx::query(
        r#"SELECT id, file_name, content_type, data
           FROM lead_attachments
           WHERE lead_id = $1 AND imported_at IS NULL AND import_refused_at IS NULL
           ORDER BY uploaded_at, id"#,
    )
    .bind(lead_id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, lead_id = %lead_id, "load questionnaire attachments for import");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to import attachments")
    })?;

    let mut imported = 0usize;
    let mut refused_now = 0usize;
    for attachment in attachments {
        let attachment_id: Uuid = attachment.try_get("id").unwrap_or_default();
        let file_name: String = attachment.try_get("file_name").unwrap_or_default();
        let content_type: Option<String> = attachment.try_get("content_type").unwrap_or_default();
        let raw_data: Vec<u8> = attachment.try_get("data").unwrap_or_default();
        let data = match state
            .message_keys
            .open_blob_with_policy(&raw_data, crate::crypto::require_encrypted_blobs())
        {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, attachment_id = %attachment_id, "decrypt questionnaire attachment for import");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to import attachments",
                ));
            }
        };

        let checked = check_lead_attachment(&file_name, content_type.as_deref(), &data).await;
        let canonical_mime = match checked {
            Ok(mime) => mime,
            Err(LeadAttachmentRefusal::ScanUnavailable) => {
                return Err(LeadAttachmentRefusal::ScanUnavailable.into_response());
            }
            Err(refusal) => {
                let code = refusal.code();
                sqlx::query(
                    r#"UPDATE lead_attachments
                       SET import_refused_at = now(), import_refusal_code = $2, data = ''::bytea
                       WHERE id = $1 AND imported_at IS NULL"#,
                )
                .bind(attachment_id)
                .bind(code)
                .execute(&state.db)
                .await
                .map_err(|error| {
                    tracing::error!(error = %error, lead_id = %lead_id, attachment_id = %attachment_id, "mark questionnaire attachment refused");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to import attachments")
                })?;
                tracing::warn!(lead_id = %lead_id, attachment_id = %attachment_id, code, "questionnaire attachment refused on import");
                refused_now += 1;
                continue;
            }
        };

        let document_exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM documents WHERE id = $1)")
                .bind(attachment_id)
                .fetch_one(&state.db)
                .await
                .unwrap_or(false);

        if !document_exists {
            let input = NewStoredDocument {
                medical_specialty: None,
                document_id: Some(attachment_id),
                document_number: None,
                patient_id: None,
                lead_id: Some(lead_id),
                order_id: None,
                appointment_id: None,
                auto_name: &file_name,
                original_filename: &file_name,
                art: "questionnaire_attachment",
                category: Some("medical"),
                status: "active",
                visibility: "internal",
                is_medical: true,
                mime_type: &canonical_mime,
                klinik: None,
                ursprung: Some("questionnaire"),
                notes: Some("Imported from the client questionnaire"),
                document_direction: Some("incoming"),
                document_variant: Some("original"),
                document_language: None,
                access_category: None,
                document_date: None,
                source_person: None,
                source_institution: None,
                addressee_person: None,
                addressee_institution: None,
                financial_status: None,
                payment_due_date: None,
                payment_date: None,
                payment_method: None,
                generated_template_id: None,
                generated_bindings: None,
                generated_manual_text: None,
                version_root_document_id: None,
                replaces_document_id: None,
                version_number: 1,
                uploaded_by,
            };
            match persist_document_file(state, &data, &input).await {
                Ok(_) => imported += 1,
                Err(response) => {
                    let created_concurrently = sqlx::query_scalar::<_, bool>(
                        "SELECT EXISTS (SELECT 1 FROM documents WHERE id = $1)",
                    )
                    .bind(attachment_id)
                    .fetch_one(&state.db)
                    .await
                    .unwrap_or(false);
                    if !created_concurrently {
                        return Err(response);
                    }
                }
            }
        }

        sqlx::query(
            r#"UPDATE lead_attachments a
               SET imported_document_id = $2, imported_at = now(),
                   data = CASE WHEN EXISTS (
                              SELECT 1 FROM documents d
                              WHERE d.id = $2 AND d.storage_key IS NOT NULL
                                AND d.file_deleted_at IS NULL)
                          THEN ''::bytea ELSE a.data END
               WHERE a.id = $1 AND a.imported_at IS NULL"#,
        )
        .bind(attachment_id)
        .bind(attachment_id)
        .execute(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, lead_id = %lead_id, attachment_id = %attachment_id, "mark questionnaire attachment imported");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to import attachments")
        })?;
    }

    let refused: Vec<Value> = sqlx::query(
        r#"SELECT id, file_name, import_refusal_code
           FROM lead_attachments
           WHERE lead_id = $1 AND import_refused_at IS NOT NULL
           ORDER BY uploaded_at, id"#,
    )
    .bind(lead_id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, lead_id = %lead_id, "list refused questionnaire attachments");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to import attachments")
    })?
    .iter()
    .map(|row| {
        json!({
            "id": row.try_get::<Uuid, _>("id").ok(),
            "file_name": row.try_get::<String, _>("file_name").ok(),
            "code": row.try_get::<Option<String>, _>("import_refusal_code").ok().flatten(),
        })
    })
    .collect();

    if imported > 0 || refused_now > 0 {
        let mut conn = state.db.acquire().await.map_err(|error| {
            tracing::error!(error = %error, lead_id = %lead_id, "audit attachment import");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to import attachments",
            )
        })?;
        audit::write_in_transaction(
            &mut conn,
            &audit::domain_event(
                "import_lead_attachments",
                Some(uploaded_by),
                "lead",
                Some(lead_id),
                json!({ "imported_count": imported, "refused_count": refused_now }),
            ),
        )
        .await
        .map_err(|error| {
            tracing::error!(error = %error, lead_id = %lead_id, "audit attachment import");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to import attachments",
            )
        })?;
    }

    Ok(AttachmentImportSummary { imported, refused })
}

pub(super) async fn import_lead_attachments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    if let Err(response) = refuse_if_converted(&state.db, lead_id).await {
        return response;
    }

    match import_lead_attachments_internal(&state, lead_id, auth.user_id).await {
        Ok(summary) => Json(summary.payload()).into_response(),
        Err(response) => response,
    }
}

pub(super) async fn lead_attachment_document_denied(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
    is_medical: bool,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(false);
    }
    let decision = crate::access::resolve_explicit_resource_access(
        &state.db,
        auth.user_id,
        auth.role,
        gmed_domain::access::resource_access::ResourceAccessRequest {
            resource_type: gmed_domain::access::resource_access::ResourceType::Document,
            resource_id: document_id,
            capability: gmed_domain::access::resource_access::AccessCapability::View,
            is_medical,
        },
    )
    .await
    .map_err(|error| {
        tracing::error!(
            error = %error,
            user_id = %auth.user_id,
            document_id = %document_id,
            "resolve explicit document access for lead attachment"
        );
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    Ok(matches!(
        decision,
        gmed_domain::access::resource_access::ResourceAccessDecision::DenySystemBoundary
            | gmed_domain::access::resource_access::ResourceAccessDecision::Deny(_)
    ))
}

pub(super) async fn download_attachment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, attachment_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsView) {
        return e;
    }
    if !lead_medical_visible(&auth) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    match sqlx::query(
        r#"SELECT attachment.file_name, attachment.content_type, attachment.data,
                  l.converted_patient_id,
                  imported.category, imported.art, imported.generated_template_id,
                  imported.compliance_kind,
                  imported.id AS imported_id,
                  imported.patient_id AS imported_patient_id,
                  COALESCE(imported.is_medical, false) AS imported_is_medical,
                  CASE WHEN imported.file_deleted_at IS NULL
                       THEN imported.storage_key END AS imported_storage_key,
                  imported.mime_type AS imported_mime_type
           FROM lead_attachments attachment
           JOIN leads l ON l.id = attachment.lead_id
           LEFT JOIN documents imported ON imported.id = attachment.imported_document_id
           WHERE attachment.id = $1 AND attachment.lead_id = $2"#,
    )
    .bind(attachment_id)
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row))
            if crate::routes::documents::consent_document_closed_to_role(auth.role, &row) =>
        {
            err(StatusCode::FORBIDDEN, "Insufficient permissions")
        }
        Ok(Some(row)) => {
            let converted_patient_id: Option<Uuid> =
                row.try_get("converted_patient_id").ok().flatten();
            let imported_patient_id: Option<Uuid> =
                row.try_get("imported_patient_id").ok().flatten();
            let target_patient_id = imported_patient_id.or(converted_patient_id);
            if let Some(patient_id) = target_patient_id {
                match crate::routes::patients::has_patient_access(&state, &auth, patient_id).await {
                    Ok(true) => {}
                    Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
                    Err(response) => return response,
                }
            }
            let imported_id: Option<Uuid> = row.try_get("imported_id").ok().flatten();
            if let Some(doc_id) = imported_id {
                let is_medical = row
                    .try_get::<bool, _>("imported_is_medical")
                    .unwrap_or(false);
                match lead_attachment_document_denied(&state, &auth, doc_id, is_medical).await {
                    Ok(true) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
                    Ok(false) => {}
                    Err(response) => return response,
                }
            }

            let file_name: String = row.try_get("file_name").unwrap_or_default();
            let mut content_type: Option<String> = row.try_get("content_type").ok().flatten();
            let raw_data: Vec<u8> = row.try_get("data").unwrap_or_default();
            let mut data: Vec<u8> = if raw_data.is_empty() {
                raw_data
            } else {
                match state
                    .message_keys
                    .open_blob_with_policy(&raw_data, crate::crypto::require_encrypted_blobs())
                {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        tracing::error!(error = %error, lead_id = %lead_id, attachment_id = %attachment_id, "decrypt questionnaire attachment");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to read attachment",
                        );
                    }
                }
            };
            if data.is_empty()
                && let Some(storage_key) = row
                    .try_get::<Option<String>, _>("imported_storage_key")
                    .ok()
                    .flatten()
            {
                let imported_mime: Option<String> =
                    row.try_get("imported_mime_type").ok().flatten();
                let document_id = imported_id.unwrap_or(attachment_id);
                match crate::routes::documents::read_document_storage_bytes(
                    document_id,
                    &storage_key,
                    imported_mime.as_deref(),
                    None,
                    None,
                )
                .await
                {
                    Ok(bytes) => {
                        data = bytes;
                        if imported_mime.is_some() {
                            content_type = imported_mime;
                        }
                    }
                    Err(error) => {
                        tracing::error!(error = %error, lead_id = %lead_id, attachment_id = %attachment_id, "read imported questionnaire attachment");
                        return err(StatusCode::NOT_FOUND, "Attachment file not found");
                    }
                }
            }

            let mime = content_type.unwrap_or_else(|| "application/octet-stream".to_string());
            let disposition = crate::content_disposition::attachment(&file_name);

            state.audit_sender.try_send(audit::domain_event(
                "download_lead_attachment",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({
                    "attachment_id": attachment_id,
                    "imported_document_id": imported_id,
                    "patient_id": target_patient_id,
                    "downloaded_by": "staff",
                }),
            ));

            match axum::response::Response::builder()
                .header("content-type", mime)
                .header("content-disposition", disposition)
                .body(Body::from(data))
            {
                Ok(response) => response.into_response(),
                Err(error) => {
                    tracing::error!(error = %error, "build lead attachment download response");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to build attachment download",
                    )
                }
            }
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Attachment not found"),
        Err(e) => {
            tracing::error!(error = %e, "download lead attachment");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) fn required_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

pub(super) fn required_env_any(names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| required_env(name))
}

#[allow(clippy::result_large_err)]
pub(super) fn check_shared_token(headers: &HeaderMap) -> Result<(), axum::response::Response> {
    let Some(expected) = required_env_any(&["LEAD_INTAKE_TOKEN", "GMED_LEAD_INTAKE_TOKEN"]) else {
        tracing::error!("LEAD_INTAKE_TOKEN / GMED_LEAD_INTAKE_TOKEN not configured");
        return Err(err(
            StatusCode::SERVICE_UNAVAILABLE,
            "Intake endpoint not configured",
        ));
    };
    let provided = headers
        .get("x-intake-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !crate::routes::lead_payer_link::same_hash(
        &crate::auth::tokens::hash_token(provided),
        &crate::auth::tokens::hash_token(expected.as_str()),
    ) {
        return Err(err(StatusCode::UNAUTHORIZED, "Invalid intake token"));
    }
    Ok(())
}

pub(super) fn str_opt(v: &Value) -> Option<String> {
    let s = v.as_str()?.trim();
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

pub(super) fn str_opt_without_zero_placeholder(v: &Value) -> Option<String> {
    let s = v.as_str()?.trim();
    if s.is_empty() || s.chars().all(|c| c == '0') {
        None
    } else {
        Some(s.to_string())
    }
}

pub(super) fn yes_no_to_bool(v: &Value) -> Option<bool> {
    match v.as_str()?.trim().to_ascii_lowercase().as_str() {
        "yes" | "true" => Some(true),
        "no" | "false" => Some(false),
        _ => None,
    }
}

pub(super) fn bool_opt(v: &Value) -> Option<bool> {
    v.as_bool()
}

pub(super) fn date_opt(v: &Value) -> Option<NaiveDate> {
    let s = v.as_str()?.trim();
    if s.is_empty() {
        return None;
    }
    ["%Y-%m-%d", "%d.%m.%Y", "%d/%m/%Y"]
        .into_iter()
        .find_map(|format| NaiveDate::parse_from_str(s, format).ok())
}

pub(super) fn string_array(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn public_line(value: String) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}

pub(super) async fn notify_lead_contact_known(
    state: &AppState,
    lead_id: Uuid,
) -> Result<(), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let recipients = unqualified_lead_recipients(&mut tx, None).await?;
    let stored = store_lead_retention_notices(
        &mut tx,
        &recipients,
        "lead_contact_known",
        "Website lead with a known e-mail or phone",
        "The e-mail or phone belongs to an existing lead or patient: check the person.",
        lead_id,
    )
    .await?;
    tx.commit().await?;
    publish_lead_retention_notices(state, lead_id, &stored).await;
    Ok(())
}

pub(super) fn first_phone(phones: &Value) -> (Option<String>, Option<String>) {
    let Some(arr) = phones.as_array() else {
        return (None, None);
    };
    let Some(first) = arr.first() else {
        return (None, None);
    };
    let number = first.get("number").and_then(str_opt);
    let kind = first.get("type").and_then(str_opt);
    (number, kind)
}

pub(super) fn public_intake_labels(
    source: Option<String>,
) -> (&'static str, &'static str, &'static str) {
    match source
        .as_deref()
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("contact") | Some("contact-form") | Some("website_contact") => (
            "website_contact",
            "Website Contact Form",
            "Lead created from website contact form",
        ),
        _ => (
            "visitor_facade",
            "Website Wizard",
            "Lead created from visitor facade",
        ),
    }
}

pub(super) struct ParsedIntake {
    pub(super) bundle: Value,
    pub(super) files: Vec<ParsedFile>,
}

pub(super) struct ParsedFile {
    pub(super) file_name: String,
    pub(super) content_type: Option<String>,
    pub(super) data: Vec<u8>,
}

pub(super) async fn parse_multipart(
    mut multipart: Multipart,
) -> Result<ParsedIntake, axum::response::Response> {
    let mut bundle_raw: Option<String> = None;
    let mut files: Vec<ParsedFile> = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| err(StatusCode::BAD_REQUEST, &format!("Invalid multipart: {e}")))?
    {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "bundle" => {
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|_| err(StatusCode::BAD_REQUEST, "Invalid bundle field"))?;
                if bytes.len() > MAX_BUNDLE_BYTES {
                    return Err(err(StatusCode::PAYLOAD_TOO_LARGE, "Bundle too large"));
                }
                let text = String::from_utf8(bytes.to_vec())
                    .map_err(|_| err(StatusCode::BAD_REQUEST, "Bundle must be UTF-8"))?;
                bundle_raw = Some(text);
            }
            "files" => {
                if files.len() >= MAX_ATTACHMENTS {
                    return Err(err(StatusCode::PAYLOAD_TOO_LARGE, "Too many attachments"));
                }
                let file_name = field
                    .file_name()
                    .map(|s| s.to_string())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| format!("attachment-{}", files.len() + 1));
                let content_type = field.content_type().map(|s| s.to_string());
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|_| err(StatusCode::BAD_REQUEST, "Failed to read attachment"))?;
                if bytes.is_empty() {
                    continue;
                }
                if bytes.len() > MAX_ATTACHMENT_BYTES {
                    return Err(err(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "Attachment exceeds 25MB limit",
                    ));
                }
                files.push(ParsedFile {
                    file_name,
                    content_type,
                    data: bytes.to_vec(),
                });
            }
            _ => {
                let _ = field.bytes().await;
            }
        }
    }

    let bundle_raw =
        bundle_raw.ok_or_else(|| err(StatusCode::BAD_REQUEST, "Missing bundle field"))?;
    let bundle: Value = serde_json::from_str(&bundle_raw)
        .map_err(|_| err(StatusCode::BAD_REQUEST, "Bundle is not valid JSON"))?;

    if !bundle.is_object() || !bundle.get("payload").is_some_and(|p| p.is_object()) {
        return Err(err(StatusCode::BAD_REQUEST, "Bundle payload missing"));
    }

    Ok(ParsedIntake { bundle, files })
}

pub(super) async fn ingest_lead_intake(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> axum::response::Response {
    if let Err(resp) = check_shared_token(&headers) {
        return resp;
    }

    let mut parsed = match parse_multipart(multipart).await {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    for file in &mut parsed.files {
        let canonical_mime = match validate_lead_attachment(
            &file.file_name,
            file.content_type.as_deref(),
            &file.data,
        )
        .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
        file.content_type = Some(canonical_mime);
    }

    let payload = &parsed.bundle["payload"];
    let first_name = public_line(str_opt(&payload["firstName"]).unwrap_or_default());
    let last_name = public_line(str_opt(&payload["lastName"]).unwrap_or_default());

    if first_name.is_empty() || last_name.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "First and last name are required",
        );
    }

    let (primary_phone, primary_phone_type) = first_phone(&payload["phones"]);
    let email = str_opt(&payload["email"])
        .map(public_line)
        .filter(|email| crate::email_address::has_valid_format(email));
    let primary_phone = primary_phone.map(public_line);
    let date_of_birth = date_opt(&payload["dateOfBirth"]);
    let no_guardians = json!([]);
    let known_contact = validate_lead_contact_identity(
        &state,
        &LeadContactIdentity {
            lead_id: None,
            patient_ids: Vec::new(),
            first_name: &first_name,
            last_name: &last_name,
            date_of_birth,
            email: email.as_deref(),
            phone: primary_phone.as_deref(),
            guardians: &no_guardians,
        },
    )
    .await
    .is_err();
    let services = string_array(&payload["services"]);
    let phones_json = if payload["phones"].is_array() {
        payload["phones"].clone()
    } else {
        json!([])
    };

    let submitted_at = parsed.bundle.get("submittedAt").and_then(str_opt);
    let flow = parsed.bundle.get("flow").and_then(str_opt);
    let locale = parsed.bundle.get("locale").and_then(str_opt);
    let primary_language =
        normalize_intake_language(payload["primaryLanguage"].as_str(), locale.as_deref());
    let (intake_source, lead_source, lifecycle_note) =
        public_intake_labels(parsed.bundle.get("source").and_then(str_opt));

    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    let remote_ip =
        crate::rate_limit::extract_forwarded_client_ip(&headers).map(|ip| ip.to_string());

    let submitted_at_parsed = submitted_at
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&chrono::Utc));

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "lead intake: begin tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Database error");
        }
    };

    let submission = [
        first_name.to_lowercase(),
        last_name.to_lowercase(),
        email.as_deref().unwrap_or_default().to_lowercase(),
        primary_phone.clone().unwrap_or_default(),
    ]
    .join("|");
    let repeated = async {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(&submission)
            .execute(&mut *tx)
            .await?;
        sqlx::query_scalar::<_, Uuid>(
            r#"SELECT id FROM leads
               WHERE lower(first_name) = $1 AND lower(last_name) = $2
                 AND lower(COALESCE(email, '')) = $3 AND COALESCE(phone, '') = $4
                 AND intake_source = $5
                 AND created_at > now() - interval '10 minutes'
               ORDER BY created_at DESC
               LIMIT 1"#,
        )
        .bind(first_name.to_lowercase())
        .bind(last_name.to_lowercase())
        .bind(email.as_deref().unwrap_or_default().to_lowercase())
        .bind(primary_phone.as_deref().unwrap_or_default())
        .bind(intake_source)
        .fetch_optional(&mut *tx)
        .await
    }
    .await;
    match repeated {
        Ok(Some(lead_id)) => {
            return (
                StatusCode::CREATED,
                Json(json!({
                    "lead_id": lead_id,
                    "attachment_count": parsed.files.len(),
                })),
            )
                .into_response();
        }
        Ok(None) => {}
        Err(e) => {
            tracing::error!(error = %e, "lead intake: repeated submission");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Database error");
        }
    }

    let insert = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO leads (
            intake_source, flow, locale, submitted_at, source,
            first_name, middle_name, last_name, suffix, date_of_birth, legal_sex,
            email, email_consent, phone, primary_phone_type, phones,
            whatsapp_consent, whatsapp_number,
            country, address_supplement, street_address, city, state, zip_code,
            primary_language, needs_interpreter,
            location, location_detailed, wants_membership, selected_program,
            can_travel, has_medical_records, records_in_accepted_language, has_travel_documents,
            currently_in_treatment, has_health_risk_for_travel,
            primary_concern_text, additional_concerns,
            services, has_insurance, insurance_covers_germany,
            preferred_location, visit_timing, message,
            consent_automated_contact, consent_healthcare,
            consent_opt_out, consent_privacy_practices,
            raw_payload, remote_ip, user_agent, qualification_status
        ) VALUES (
            $49, $1, $2, $3, $50,
            $4, $5, $6, $7, $8, $9,
            $10, $11, $12, $13, $14,
            $15, $16,
            $17, $51, $18, $19, $20, $21,
            $22, $23,
            $24, $25, $26, $27,
            $28, $29, $30, $31,
            $32, $33,
            $34, $35,
            $36, $37, $38,
            $39, $40, $41,
            $42, $43, $44, $45,
            $46, $47::inet, $48, 'new'
        ) RETURNING id"#,
    )
    .bind(flow)
    .bind(locale)
    .bind(submitted_at_parsed)
    .bind(&first_name)
    .bind(str_opt(&payload["middleName"]))
    .bind(&last_name)
    .bind(str_opt(&payload["suffix"]))
    .bind(date_of_birth)
    .bind(str_opt(&payload["legalSex"]))
    .bind(email)
    .bind(bool_opt(&payload["emailConsent"]))
    .bind(primary_phone)
    .bind(primary_phone_type)
    .bind(phones_json)
    .bind(bool_opt(&payload["whatsappConsent"]))
    .bind(str_opt(&payload["whatsappNumber"]))
    .bind(str_opt(&payload["country"]))
    .bind(str_opt(&payload["streetAddress"]))
    .bind(str_opt(&payload["city"]))
    .bind(str_opt_without_zero_placeholder(&payload["state"]))
    .bind(str_opt_without_zero_placeholder(&payload["zipCode"]))
    .bind(primary_language)
    .bind(yes_no_to_bool(&payload["needsInterpreter"]))
    .bind(str_opt(&payload["location"]))
    .bind(str_opt(&payload["locationDetailed"]))
    .bind(yes_no_to_bool(&payload["wantsMembership"]))
    .bind(str_opt(&payload["selectedProgram"]))
    .bind(yes_no_to_bool(&payload["canTravel"]))
    .bind(str_opt(&payload["hasMedicalRecords"]))
    .bind(yes_no_to_bool(&payload["recordsInAcceptedLanguage"]))
    .bind(yes_no_to_bool(&payload["hasTravelDocuments"]))
    .bind(yes_no_to_bool(&payload["currentlyInTreatment"]))
    .bind(yes_no_to_bool(&payload["hasHealthRiskForTravel"]))
    .bind(str_opt(&payload["primaryConcernText"]))
    .bind(str_opt(&payload["additionalConcerns"]))
    .bind(services)
    .bind(yes_no_to_bool(&payload["hasInsurance"]))
    .bind(str_opt(&payload["insuranceCoversGermany"]))
    .bind(str_opt(&payload["preferredLocation"]))
    .bind(str_opt(&payload["visitTiming"]))
    .bind(str_opt(&payload["message"]))
    .bind(
        payload["consentAutomatedContact"]
            .as_bool()
            .unwrap_or(false),
    )
    .bind(payload["consentHealthcare"].as_bool().unwrap_or(false))
    .bind(payload["consentOptOut"].as_bool().unwrap_or(false))
    .bind(
        payload["consentPrivacyPractices"]
            .as_bool()
            .unwrap_or(false),
    )
    .bind(&parsed.bundle)
    .bind(remote_ip)
    .bind(user_agent)
    .bind(intake_source)
    .bind(lead_source)
    .bind(str_opt(&payload["addressSupplement"]))
    .fetch_one(&mut *tx)
    .await;

    let lead_id = match insert {
        Ok(id) => id,
        Err(e) => {
            tracing::error!(error = %e, "lead intake: insert");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to store lead");
        }
    };

    for file in &parsed.files {
        let sealed_data = match state.message_keys.seal_blob(&file.data) {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::error!(error = %error, lead = %lead_id, "lead intake: seal attachment");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to store attachment",
                );
            }
        };
        let attach = sqlx::query(
            r#"INSERT INTO lead_attachments
                (lead_id, file_name, content_type, size_bytes, data)
               VALUES ($1, $2, $3, $4, $5)"#,
        )
        .bind(lead_id)
        .bind(&file.file_name)
        .bind(&file.content_type)
        .bind(file.data.len() as i64)
        .bind(&sealed_data)
        .execute(&mut *tx)
        .await;

        if let Err(e) = attach {
            tracing::error!(error = %e, lead = %lead_id, "lead intake: attachment insert");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to store attachment",
            );
        }
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "lead intake: commit");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Database error");
    }

    tracing::info!(
        lead_id = %lead_id,
        attachments = parsed.files.len(),
        "lead intake stored from visitor facade"
    );
    if known_contact && let Err(error) = notify_lead_contact_known(&state, lead_id).await {
        tracing::warn!(%lead_id, %error, "notify known contact of a website lead");
    }

    if let Err(resp) = crate::routes::workflow_lifecycle::record_event(
        &state,
        crate::routes::workflow_lifecycle::RecordEvent {
            entity_type: "lead",
            entity_id: lead_id,
            from_stage: None,
            to_stage: "new",
            transition_kind: "created",
            changed_by: None,
            note: Some(lifecycle_note),
            metadata: json!({
                "source": lead_source,
                "intake_source": intake_source,
                "attachment_count": parsed.files.len(),
            }),
        },
    )
    .await
    {
        return resp;
    }
    crate::realtime::publish_lead_event(
        &state,
        None,
        "lead.created",
        lead_id,
        json!({
            "source": lead_source,
            "intake_source": intake_source,
            "attachment_count": parsed.files.len(),
        }),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(json!({
            "lead_id": lead_id,
            "attachment_count": parsed.files.len(),
        })),
    )
        .into_response()
}
