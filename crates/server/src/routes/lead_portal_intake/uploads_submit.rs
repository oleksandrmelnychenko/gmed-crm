use super::*;

pub(super) async fn upload_my_lead_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    multipart: Multipart,
) -> axum::response::Response {
    store_my_upload(state, auth, lead_id, multipart, UploadKind::Medical, None).await
}

pub(super) async fn upload_my_identity_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    multipart: Multipart,
) -> axum::response::Response {
    store_my_upload(state, auth, lead_id, multipart, UploadKind::Identity, None).await
}

pub(super) async fn upload_my_funds_proof(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    multipart: Multipart,
) -> axum::response::Response {
    store_my_upload(
        state,
        auth,
        lead_id,
        multipart,
        UploadKind::SelfFundsProof,
        None,
    )
    .await
}

pub(crate) const IDENTITY_DOCUMENT_MIME_TYPES: [&str; 3] =
    ["application/pdf", "image/jpeg", "image/png"];

pub(crate) const LEAD_UPLOAD_ACCEPT: &str = ".pdf,.jpg,.jpeg,.png";

pub(crate) fn is_heic_upload(file_name: &str, content_type: Option<&str>, data: &[u8]) -> bool {
    let name = file_name.trim().to_ascii_lowercase();
    let declared = content_type.unwrap_or_default().trim().to_ascii_lowercase();
    name.ends_with(".heic")
        || name.ends_with(".heif")
        || matches!(declared.as_str(), "image/heic" | "image/heif")
        || (data.len() >= 12
            && &data[4..8] == b"ftyp"
            && matches!(
                &data[8..12],
                b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1"
            ))
}

pub(crate) fn unsupported_upload(heic: bool) -> axum::response::Response {
    coded(
        StatusCode::UNPROCESSABLE_ENTITY,
        "unsupported_file_type",
        if heic {
            "HEIC photos cannot be accepted; export the photo as JPG and upload it again"
        } else {
            "Upload the document as PDF, JPG or PNG"
        },
        if heic {
            json!({ "format": "heic", "accept": LEAD_UPLOAD_ACCEPT })
        } else {
            json!({ "accept": LEAD_UPLOAD_ACCEPT })
        },
    )
}

pub(crate) fn content_sha256(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(data))
}

pub(crate) async fn is_duplicate_upload(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    kind: UploadKind,
    representative_id: Option<Uuid>,
    sha256: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1 FROM lead_portal_uploads u
               JOIN documents d ON d.id = u.document_id
               WHERE u.lead_id = $1 AND u.kind = $2
                 AND u.representative_id IS NOT DISTINCT FROM $3
                 AND u.content_sha256 = $4
                 AND u.withdrawn_at IS NULL AND d.file_deleted_at IS NULL
           )"#,
    )
    .bind(lead_id)
    .bind(kind.as_str())
    .bind(representative_id)
    .bind(sha256)
    .fetch_one(conn)
    .await
}

pub(crate) fn duplicate_document() -> axum::response::Response {
    coded(
        StatusCode::CONFLICT,
        "duplicate_document",
        "This file is already uploaded",
        json!({}),
    )
}

pub(crate) async fn read_upload_file(
    multipart: &mut Multipart,
) -> Result<(String, Option<String>, Vec<u8>), axum::response::Response> {
    let mut file: Option<(String, Option<String>, Vec<u8>)> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() != Some("file") {
            continue;
        }
        let file_name = field
            .file_name()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or("document")
            .chars()
            .take(200)
            .collect::<String>();
        let content_type = field.content_type().map(ToOwned::to_owned);
        match field.bytes().await {
            Ok(bytes) if bytes.len() > MAX_FILE_SIZE => {
                return Err(crate::file_sniff::upload_too_large(MAX_FILE_SIZE));
            }
            Ok(bytes) => file = Some((file_name, content_type, bytes.to_vec())),
            Err(error) => {
                tracing::warn!(%error, "read lead portal upload");
                return Err(crate::file_sniff::upload_read_failure(
                    &error,
                    MAX_FILE_SIZE,
                ));
            }
        }
    }
    file.filter(|(_, _, data)| !data.is_empty())
        .ok_or_else(|| err(StatusCode::BAD_REQUEST, "No file uploaded"))
}

pub(crate) async fn store_my_upload(
    state: AppState,
    auth: AuthUser,
    lead_id: Uuid,
    mut multipart: Multipart,
    upload_kind: UploadKind,
    representative_id: Option<Uuid>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let kind = match my_lead_access(&state, lead_id, auth.user_id).await {
        Ok(Some(kind)) => kind,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "resolve request"),
    };
    let representative = match (upload_kind.of_representative(), representative_id) {
        (false, _) => None,
        (true, Some(representative_id)) => {
            match lead_representatives::upload_target(&state, lead_id, representative_id).await {
                Ok(Some(name)) => Some((representative_id, name)),
                Ok(None) => return err(StatusCode::NOT_FOUND, "Representative not found"),
                Err(error) => return internal(error, "resolve representative"),
            }
        }
        (true, None) => return err(StatusCode::NOT_FOUND, "Representative not found"),
    };
    let Some(consent_purpose) = upload_kind.consent() else {
        return not_found();
    };
    let refused = match state.db.acquire().await {
        Ok(mut conn) => {
            refused_after_send(&mut conn, lead_id, auth.user_id, upload_kind.after_send()).await
        }
        Err(error) => Err(error),
    };
    match refused {
        Ok(false) => {}
        Ok(true) => return request_already_sent(),
        Err(error) => return internal(error, "check the sent request"),
    }
    if upload_kind == UploadKind::SelfFundsProof {
        let self_payer = match state.db.acquire().await {
            Ok(mut conn) => pays_himself(&mut conn, lead_id).await,
            Err(error) => Err(error),
        };
        match self_payer {
            Ok(true) => {}
            Ok(false) => return payer_not_self(),
            Err(error) => return internal(error, "load payer"),
        }
    }
    if upload_kind == UploadKind::RelationshipProof {
        let third_party = match state.db.acquire().await {
            Ok(mut conn) => lead_payer::load_declaration(&mut conn, lead_id)
                .await
                .map(|payer| payer.is_some_and(|payer| payer.is_third_party())),
            Err(error) => Err(error),
        };
        match third_party {
            Ok(true) => {}
            Ok(false) => {
                return coded(
                    StatusCode::CONFLICT,
                    "payer_not_third_party",
                    "The proof of the relationship is asked when another person pays",
                    json!({}),
                );
            }
            Err(error) => return internal(error, "load payer"),
        }
    }
    match active_consent(&state.db, lead_id, auth.user_id, consent_purpose).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return match consent_purpose {
                ConsentPurpose::HealthData => coded(
                    StatusCode::FORBIDDEN,
                    "health_consent_required",
                    "Consent to the processing of health data is required before uploading",
                    json!({ "version": HEALTH_CONSENT_VERSION }),
                ),
                ConsentPurpose::InquiryProcessing => coded(
                    StatusCode::FORBIDDEN,
                    "inquiry_consent_required",
                    "Please agree to the processing of your data for the request first",
                    json!({
                        "purpose": ConsentPurpose::InquiryProcessing.consent_type(),
                        "version": ConsentPurpose::InquiryProcessing.version(),
                    }),
                ),
            };
        }
        Err(error) => return internal(error, "load consent"),
    }

    let (file_name, content_type, data) = match read_upload_file(&mut multipart).await {
        Ok(file) => file,
        Err(response) => return response,
    };
    let sha256 = content_sha256(&data);
    let representative_key = representative.as_ref().map(|(id, _)| *id);
    let duplicate = match state.db.acquire().await {
        Ok(mut conn) => {
            is_duplicate_upload(&mut conn, lead_id, upload_kind, representative_key, &sha256).await
        }
        Err(error) => Err(error),
    };
    match duplicate {
        Ok(false) => {}
        Ok(true) => return duplicate_document(),
        Err(error) => return internal(error, "check duplicate upload"),
    }

    let active_uploads: i64 = match sqlx::query_scalar(
        r#"SELECT count(*) FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.lead_id = $1 AND u.withdrawn_at IS NULL AND d.file_deleted_at IS NULL
             AND u.kind NOT IN ('payer_identity', 'payer_funds_proof') AND u.access_kind <> 'staff'"#,
    )
    .bind(lead_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(count) => count,
        Err(error) => return internal(error, "count uploads"),
    };
    if active_uploads >= MAX_PORTAL_UPLOADS {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_many_documents",
            "Too many documents for this request",
            json!({ "max_documents": MAX_PORTAL_UPLOADS }),
        );
    }

    let person = representative
        .as_ref()
        .map(|(_, name)| name.as_str())
        .unwrap_or_default();
    let StoredUpload {
        document_id,
        file_size,
        storage_key,
        mime_type,
    } = match store_upload_document(
        &state,
        lead_id,
        upload_kind,
        person,
        &file_name,
        content_type.as_deref(),
        &data,
        auth.user_id,
        kind == AccessKind::Staff,
    )
    .await
    {
        Ok(stored) => stored,
        Err(response) => return response,
    };
    let medical = upload_kind == UploadKind::Medical;

    let mut upload_limit_reached = false;
    let mut duplicate_found = false;
    let mut sent_refused = false;
    let mut added_after_send = false;
    let mut replaced = ReplacedRefusedCopies::default();
    let mut staging_failed: Option<axum::response::Response> = None;
    let registered = async {
        let mut tx = state.db.begin().await?;
        let Some((kind, _)) = lock_my_lead(&mut tx, lead_id, auth.user_id).await? else {
            return Ok::<_, sqlx::Error>(None);
        };
        if refused_after_send(&mut tx, lead_id, auth.user_id, upload_kind.after_send()).await? {
            sent_refused = true;
            return Ok(None);
        }
        added_after_send = medical && request_sent(&mut tx, lead_id).await?;
        if is_duplicate_upload(&mut tx, lead_id, upload_kind, representative_key, &sha256).await? {
            duplicate_found = true;
            return Ok(None);
        }
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM lead_portal_uploads u
             JOIN documents d ON d.id = u.document_id
             WHERE u.lead_id = $1 AND u.withdrawn_at IS NULL AND d.file_deleted_at IS NULL
               AND u.kind NOT IN ('payer_identity', 'payer_funds_proof') AND u.access_kind <> 'staff'",
        )
        .bind(lead_id)
        .fetch_one(&mut *tx)
        .await?;
        if count >= MAX_PORTAL_UPLOADS {
            upload_limit_reached = true;
            return Ok(None);
        }
        let uploaded_at = portal_update_time(&mut tx).await?;
        let Some((consent_id, _)) =
            active_consent(&mut *tx, lead_id, auth.user_id, consent_purpose).await?
        else {
            return Ok(None);
        };
        if upload_kind == UploadKind::SelfFundsProof && !pays_himself(&mut tx, lead_id).await? {
            return Ok(None);
        }
        if upload_kind == UploadKind::RelationshipProof
            && !lead_payer::load_declaration(&mut tx, lead_id)
                .await?
                .is_some_and(|payer| payer.is_third_party())
        {
            return Ok(None);
        }
        if let Some((representative_id, _)) = &representative
            && !lead_representatives::ensure_row_for_upload(
                &mut tx,
                lead_id,
                *representative_id,
                auth.user_id,
            )
            .await?
        {
            return Ok(None);
        }
        sqlx::query(
            r#"INSERT INTO lead_portal_uploads
                   (document_id, lead_id, uploaded_by, access_kind, consent_record_id, kind,
                    representative_id, created_at, content_sha256)
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"#,
        )
        .bind(document_id)
        .bind(lead_id)
        .bind(auth.user_id)
        .bind(kind.as_str())
        .bind(consent_id)
        .bind(upload_kind.as_str())
        .bind(representative.as_ref().map(|(id, _)| *id))
        .bind(uploaded_at)
        .bind(&sha256)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "lead_portal_upload_document",
                Some(auth.user_id),
                "document",
                Some(document_id),
                json!({
                    "lead_id": lead_id,
                    "access_kind": kind.as_str(),
                    "consent_record_id": consent_id,
                    "mime_type": mime_type,
                    "file_size": file_size,
                    "is_medical": medical,
                    "kind": upload_kind.as_str(),
                    "representative_id": representative.as_ref().map(|(id, _)| *id),
                }),
            ),
        )
        .await?;
        if let Err(response) = replace_refused_identity_copies(
            &mut tx,
            lead_id,
            upload_kind,
            representative_key,
            document_id,
            auth.user_id,
            kind,
            uploaded_at,
            &mut replaced,
        )
        .await?
        {
            staging_failed = Some(response);
            return Ok(None);
        }
        tx.commit().await?;
        Ok(Some(kind))
    }
    .await;
    if matches!(registered, Ok(Some(_))) {
        for staged in &replaced.staged {
            crate::routes::documents::finalize_staged_document_delete(staged).await;
        }
        for storage_key in &replaced.translated_document_files {
            crate::routes::documents::remove_document_blob(storage_key).await;
        }
    } else {
        for staged in &replaced.staged {
            crate::routes::documents::rollback_staged_document_delete(staged).await;
        }
    }
    match registered {
        Ok(Some(_)) => {}
        Ok(None) => {
            discard_stored_document(&state, document_id, &storage_key).await;
            if duplicate_found {
                return duplicate_document();
            }
            if sent_refused {
                return request_already_sent();
            }
            if let Some(response) = staging_failed {
                return response;
            }
            return if upload_limit_reached {
                coded(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "too_many_documents",
                    "Too many documents for this request",
                    json!({ "max_documents": MAX_PORTAL_UPLOADS }),
                )
            } else {
                not_found()
            };
        }
        Err(error) => {
            discard_stored_document(&state, document_id, &storage_key).await;
            return internal(error, "register upload");
        }
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({
            "change": "document_uploaded",
            "document_id": document_id,
            "access_kind": kind.as_str(),
            "kind": upload_kind.as_str(),
            "replaced_document_ids": replaced.document_ids,
            "added_after_submit": added_after_send,
        }),
    )
    .await;
    if added_after_send {
        notify_documents_added(&state, lead_id).await;
    }
    if upload_kind.of_representative() {
        lead_representatives::publish_cabinet_change(&state, lead_id, auth.user_id, kind).await;
    }
    match request_payload(&state, lead_id, auth.user_id, kind).await {
        Ok(payload) => (StatusCode::CREATED, Json(payload)).into_response(),
        Err(error) => internal(error, "load request"),
    }
}

pub(crate) const STAFF_UPLOAD_SOURCE: &str = "gmed_staff";

pub(crate) struct StoredUpload {
    pub document_id: Uuid,
    pub file_size: i64,
    pub storage_key: String,
    pub mime_type: String,
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn store_upload_document(
    state: &AppState,
    lead_id: Uuid,
    upload_kind: UploadKind,
    person: &str,
    file_name: &str,
    content_type: Option<&str>,
    data: &[u8],
    uploaded_by: Uuid,
    by_staff: bool,
) -> Result<StoredUpload, axum::response::Response> {
    if is_heic_upload(file_name, content_type, data) {
        return Err(unsupported_upload(true));
    }
    let mime_type =
        crate::routes::leads::validate_lead_attachment(file_name, content_type, data).await?;
    let medical = upload_kind == UploadKind::Medical;
    if !IDENTITY_DOCUMENT_MIME_TYPES.contains(&mime_type.as_str()) {
        return Err(unsupported_upload(false));
    }
    let Some((auto_name, art, category, access_category)) =
        upload_document_meta(upload_kind, person, file_name)
    else {
        return Err(not_found());
    };
    let input = NewStoredDocument {
        medical_specialty: None,
        document_id: None,
        document_number: None,
        patient_id: None,
        lead_id: Some(lead_id),
        order_id: None,
        appointment_id: None,
        auto_name: &auto_name,
        original_filename: file_name,
        art,
        category: Some(category),
        status: "active",
        visibility: "internal",
        is_medical: medical,
        mime_type: &mime_type,
        klinik: None,
        ursprung: Some(if by_staff {
            STAFF_UPLOAD_SOURCE
        } else {
            "lead_portal"
        }),
        notes: None,
        document_direction: Some("incoming"),
        document_variant: Some("original"),
        document_language: None,
        access_category: Some(access_category),
        document_date: Some(crate::app_time::today()),
        source_person: Some(if by_staff {
            STAFF_UPLOAD_SOURCE
        } else {
            "patient_portal"
        }),
        source_institution: None,
        addressee_person: None,
        addressee_institution: Some("GMED"),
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
    let (document_id, file_size, _, storage_key) =
        persist_document_file(state, data, &input).await?;
    Ok(StoredUpload {
        document_id,
        file_size,
        storage_key,
        mime_type,
    })
}

pub(crate) async fn discard_stored_document(
    state: &AppState,
    document_id: Uuid,
    storage_key: &str,
) {
    if let Err(error) = sqlx::query("DELETE FROM documents WHERE id = $1")
        .bind(document_id)
        .execute(&state.db)
        .await
    {
        tracing::error!(%error, %document_id, "discard unregistered lead portal upload");
        return;
    }
    if let Ok(Some(staged)) =
        crate::routes::documents::stage_document_file_delete(Some(storage_key)).await
    {
        crate::routes::documents::finalize_staged_document_delete(&staged).await;
    }
}

pub(super) async fn withdraw_my_lead_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, document_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let kind = match lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some((kind, _))) => kind,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "lock request"),
    };
    let upload = match sqlx::query(
        r#"SELECT u.uploaded_by, u.reviewed_at, u.kind, d.storage_key, d.patient_id, d.lead_id,
                  COALESCE(u.created_at <= CASE u.kind
                    WHEN 'identity' THEN (SELECT g.id_data_entered_at FROM lead_gwg_declarations g WHERE g.lead_id = u.lead_id)
                    WHEN 'representative_identity' THEN (SELECT r.id_data_entered_at FROM lead_representatives r WHERE r.lead_id = u.lead_id AND r.contact_id = u.representative_id)
                  END, false) AS identity_in_use,
                  d.signed_at,
                  EXISTS(SELECT 1 FROM document_shares s WHERE s.document_id = d.id) AS shared,
                  EXISTS(SELECT 1 FROM document_review_events r WHERE r.document_id = d.id)
                      AS in_review
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.document_id = $1
             AND u.lead_id = $2
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL
           FOR UPDATE OF u, d"#,
    )
    .bind(document_id)
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(error) => return internal(error, "lock upload"),
    };
    if upload
        .try_get::<Option<Uuid>, _>("uploaded_by")
        .ok()
        .flatten()
        != Some(auth.user_id)
    {
        return err(
            StatusCode::FORBIDDEN,
            "Only the person who uploaded the document can remove it",
        );
    }
    let upload_kind: String = upload.try_get("kind").unwrap_or_default();
    let of_payer = PAYER_UPLOAD_KINDS.contains(&upload_kind.as_str());
    if of_payer {
        match crate::routes::lead_payer_link::payer_submitted_at(&mut tx, lead_id).await {
            Ok(None) => {}
            Ok(Some(_)) => {
                return coded(
                    StatusCode::CONFLICT,
                    "payer_submitted",
                    "The payer's answers are sent; ask GMED to change them",
                    json!({}),
                );
            }
            Err(error) => return internal(error, "load payer statement"),
        }
    } else {
        let open = match upload_kind.as_str() {
            "medical" => AfterSend::Closed,
            "identity" | lead_representatives::UPLOAD_IDENTITY => AfterSend::IdentityCopy,
            _ => AfterSend::FollowUp,
        };
        if let Some(refusal) = after_send_refusal(&mut tx, lead_id, auth.user_id, open).await {
            return refusal;
        }
    }
    let reviewed = upload
        .try_get::<Option<DateTime<Utc>>, _>("reviewed_at")
        .ok()
        .flatten()
        .is_some();
    let in_use = upload
        .try_get::<Option<Uuid>, _>("patient_id")
        .ok()
        .flatten()
        .is_some()
        || upload.try_get::<Option<Uuid>, _>("lead_id").ok().flatten() != Some(lead_id)
        || upload
            .try_get::<Option<DateTime<Utc>>, _>("signed_at")
            .ok()
            .flatten()
            .is_some()
        || upload.try_get::<bool, _>("shared").unwrap_or(true)
        || upload.try_get::<bool, _>("in_review").unwrap_or(true);
    let identity_in_use = upload
        .try_get::<bool, _>("identity_in_use")
        .unwrap_or(false);
    if reviewed || in_use || identity_in_use {
        return coded(
            StatusCode::CONFLICT,
            if identity_in_use {
                "upload_in_use"
            } else {
                "upload_reviewed"
            },
            "Staff have already taken over this document; ask them to remove it",
            json!({}),
        );
    }
    let storage_key: Option<String> = upload.try_get("storage_key").ok().flatten();
    let of_representative = [
        lead_representatives::UPLOAD_IDENTITY,
        lead_representatives::UPLOAD_AUTHORITY,
    ]
    .contains(&upload_kind.as_str());
    let staged =
        match crate::routes::documents::stage_document_file_delete(storage_key.as_deref()).await {
            Ok(staged) => staged,
            Err(response) => return response,
        };
    let result = async {
        sqlx::query(
            r#"UPDATE documents
               SET status = 'archived',
                   visibility = 'internal',
                   storage_key = NULL,
                   file_deleted_at = now(),
                   file_deleted_by = $2,
                   file_delete_reason = 'Removed by the patient in the portal before review'
               WHERE id = $1"#,
        )
        .bind(document_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await?;
        let derived = crate::routes::documents::purge_document_derived_content_in_tx(
            &mut tx,
            &[document_id],
            Some(auth.user_id),
        )
        .await?;
        let withdrawn_at = portal_update_time(&mut tx).await?;
        sqlx::query("UPDATE lead_portal_uploads SET withdrawn_at = $2 WHERE document_id = $1")
            .bind(document_id)
            .bind(withdrawn_at)
            .execute(&mut *tx)
            .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "lead_portal_withdraw_document",
                Some(auth.user_id),
                "document",
                Some(document_id),
                json!({
                    "lead_id": lead_id,
                    "access_kind": kind.as_str(),
                    "kind": upload_kind,
                    "file_removed_from_disk": staged.is_some(),
                    "derived_content_removed": derived,
                }),
            ),
        )
        .await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(derived)
    }
    .await;
    let derived = match result {
        Ok(derived) => derived,
        Err(error) => {
            if let Some(staged) = staged.as_ref() {
                crate::routes::documents::rollback_staged_document_delete(staged).await;
            }
            return internal(error, "withdraw upload");
        }
    };
    if let Some(staged) = staged.as_ref() {
        crate::routes::documents::finalize_staged_document_delete(staged).await;
    }
    for storage_key in &derived.translated_document_files {
        crate::routes::documents::remove_document_blob(storage_key).await;
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "document_withdrawn", "document_id": document_id, "access_kind": kind.as_str() }),
    )
    .await;
    if of_representative {
        lead_representatives::publish_cabinet_change(&state, lead_id, auth.user_id, kind).await;
    }
    if of_payer {
        crate::realtime::publish_lead_event(
            &state,
            Some(auth.user_id),
            "lead.portal_updated",
            lead_id,
            json!({ "change": "payer_link", "access_kind": kind.as_str() }),
        )
        .await;
    }
    match request_payload(&state, lead_id, auth.user_id, kind).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => internal(error, "load request"),
    }
}

#[derive(Default, Deserialize)]
pub(super) struct SubmitRequest {
    #[serde(default)]
    pub(super) declared_correct: bool,
    #[serde(default)]
    pub(super) recorded_how: Option<String>,
    #[serde(default)]
    pub(super) recorded_note: Option<String>,
}

pub(super) async fn submit_my_lead_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let submit = serde_json::from_slice::<SubmitRequest>(&body).unwrap_or_default();
    let declared_correct = submit.declared_correct;
    if !declared_correct {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "declaration_required",
            "Please confirm that the information is complete and true",
            json!({}),
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let (kind, row) = match lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some(found)) => found,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "lock request"),
    };
    let recorded = if kind == AccessKind::Staff {
        match staff_consent_record(
            submit.recorded_how.as_deref(),
            submit.recorded_note.as_deref(),
            auth.user_id,
        ) {
            Ok(record) => Some(record),
            Err(response) => return response,
        }
    } else {
        None
    };
    if row
        .try_get::<Option<DateTime<Utc>>, _>("portal_submitted_at")
        .ok()
        .flatten()
        .is_some()
    {
        drop(tx);
        return match request_payload(&state, lead_id, auth.user_id, kind).await {
            Ok(payload) => Json(payload).into_response(),
            Err(error) => internal(error, "load submitted request"),
        };
    }
    let data = PersonalData::from_row(&row);
    let payer = match lead_payer::load_declaration(&mut tx, lead_id).await {
        Ok(payer) => payer,
        Err(error) => return internal(error, "load payer"),
    };
    let identification = match load_identification(&mut *tx, lead_id).await {
        Ok((identification, _)) => identification,
        Err(error) => return internal(error, "load identification"),
    };
    let identity_uploaded = match identity_document_uploaded(&mut tx, lead_id).await {
        Ok(uploaded) => uploaded,
        Err(error) => return internal(error, "load identity documents"),
    };
    let representation = match lead_representatives::load(&mut tx, lead_id).await {
        Ok(representation) => representation.unwrap_or_default(),
        Err(error) => return internal(error, "load representation"),
    };
    let extra = match extra_state(
        &mut tx,
        lead_id,
        payer.as_ref(),
        &representation.representation,
        route_caller(kind, auth.user_id),
    )
    .await
    {
        Ok(extra) => extra,
        Err(error) => return internal(error, "load extra questions"),
    };
    let base = match crate::risk::cabinet::base_extra(&mut tx, lead_id, payer.as_ref()).await {
        Ok(base) => base,
        Err(error) => return internal(error, "load request reason"),
    };
    let stored_recipient = match lead_invoice_recipient::load(&mut tx, lead_id).await {
        Ok(stored) => stored,
        Err(error) => return internal(error, "load invoice recipient"),
    };
    let paying_parent =
        lead_representatives::payer_same_person(&representation.representation, payer.as_ref())
            .is_some();
    let today = crate::app_time::today();
    let mut recipient = stored_recipient.unwrap_or_default();
    let _ = lead_invoice_recipient::resolve_parent(&mut recipient, &representation.representation);
    let mut missing = with_invoice_recipient(
        missing_for_submit(
            &data,
            payer.as_ref(),
            &identification,
            identity_uploaded,
            lead_representatives::missing_for_submit(&representation, today),
            payment_route_by(
                payer.as_ref(),
                &representation.representation,
                route_caller(kind, auth.user_id),
            ),
            extra,
            today,
            &base,
        ),
        &recipient,
        payer.as_ref(),
        paying_parent,
        identification
            .payment_background
            .as_deref()
            .is_some_and(|reason| !reason.trim().is_empty()),
    );
    missing.extend(lead_invoice_recipient::parent_recipient_missing(
        &recipient,
        &representation.representation,
    ));
    if !missing.is_empty() {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "personal_data_incomplete",
            "Please complete the personal data first",
            json!({ "missing": missing }),
        );
    }
    let follow_up = match crate::risk::cabinet::follow_up_json(&mut tx, lead_id, auth.user_id).await
    {
        Ok(follow_up) => follow_up,
        Err(error) => return internal(error, "load pre-submission country questions"),
    };
    if follow_up["before_submit"] == json!(true) {
        let open: Map<String, Value> = follow_up["missing"]
            .as_object()
            .map(|missing| {
                missing
                    .iter()
                    .filter(|(_, keys)| keys.as_array().is_some_and(|keys| !keys.is_empty()))
                    .map(|(block, keys)| (block.clone(), keys.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if !open.is_empty() {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "follow_up_incomplete",
                "Please complete the additional information before sending your request",
                json!({ "missing": open, "before_submit": true }),
            );
        }
    }
    let inquiry_consent = match active_consent(
        &mut *tx,
        lead_id,
        auth.user_id,
        ConsentPurpose::InquiryProcessing,
    )
    .await
    {
        Ok(consent) => consent,
        Err(error) => return internal(error, "load consent"),
    };
    let Some((inquiry_consent_id, _)) = inquiry_consent else {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "inquiry_consent_required",
            "Please agree to the processing of your data for the request first",
            json!({ "purpose": ConsentPurpose::InquiryProcessing.consent_type() }),
        );
    };
    if let Some(refusal) = health_consent_refusal(&mut tx, lead_id, &auth, kind).await {
        return refusal;
    }
    let (documents, identity_documents, representative_documents, self_funds_documents): (
        i64,
        i64,
        i64,
        i64,
    ) = match sqlx::query_as(
        r#"SELECT count(*) FILTER (WHERE u.kind = 'medical'),
                      count(*) FILTER (WHERE u.kind = 'identity'),
                      count(*) FILTER (WHERE u.representative_id IS NOT NULL),
                      count(*) FILTER (WHERE u.kind = 'self_funds_proof')
               FROM lead_portal_uploads u
               JOIN documents d ON d.id = u.document_id
               WHERE u.lead_id = $1 AND u.withdrawn_at IS NULL AND d.file_deleted_at IS NULL"#,
    )
    .bind(lead_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(counts) => counts,
        Err(error) => return internal(error, "count uploads"),
    };
    let submitted_at = match portal_update_time(&mut tx).await {
        Ok(now) => now,
        Err(error) => return internal(error, "read portal submission time"),
    };
    if let Err(error) = sqlx::query(
        r#"UPDATE leads
           SET portal_submitted_at = $3, portal_submitted_by = $2, updated_at = $3
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .bind(auth.user_id)
    .bind(submitted_at)
    .execute(&mut *tx)
    .await
    {
        return internal(error, "mark submitted");
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE lead_gwg_declarations
           SET declared_correct_at = $3, declared_correct_by = $2
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(auth.user_id)
    .bind(submitted_at)
    .execute(&mut *tx)
    .await
    {
        return internal(error, "record declaration");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "lead_portal_submit",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({
                "access_kind": kind.as_str(),
                "filled_fields": data.filled_count(),
                "total_fields": PROGRESS_FIELDS.len(),
                "documents": documents,
                "identity_documents": identity_documents,
                "representatives": representation.representation.representatives.len(),
                "representative_documents": representative_documents,
                "self_funds_documents": self_funds_documents,
                "declared_correct": true,
                "inquiry_consent_record_id": inquiry_consent_id,
                "recorded_by_staff": recorded,
            }),
        ),
    )
    .await
    {
        return internal(error, "audit submit");
    }
    if let Err(error) = crate::risk::store::start(
        &mut tx,
        lead_id,
        crate::risk::store::Cause::Cabinet,
        Some(auth.user_id),
        false,
    )
    .await
    {
        return internal(error, "start risk assessment");
    }
    if let Err(error) =
        crate::risk::cabinet::answer_complete_follow_up(&mut tx, lead_id, auth.user_id).await
    {
        return internal(error, "record follow-up");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit submit");
    }
    let payer_link_ready =
        match crate::routes::lead_payer_link::link_can_be_sent(&state, lead_id).await {
            Ok(ready) => ready,
            Err(error) => {
                tracing::warn!(%error, %lead_id, "check payer link gate for the notification");
                false
            }
        };
    if kind != AccessKind::Staff {
        notify_lead_staff_with(
            &state,
            lead_id,
            "lead_portal_submitted",
            "Patient sent the request data",
            &format!(
                "Personal data: {} of {} fields, {} documents.{}",
                data.filled_count(),
                PROGRESS_FIELDS.len(),
                documents,
                if payer_link_ready {
                    " The payer link can be sent now."
                } else {
                    ""
                }
            ),
            Some(json!({
                "filled": data.filled_count(),
                "total": PROGRESS_FIELDS.len(),
                "documents": documents,
                "payer_link_ready": payer_link_ready,
            })),
        )
        .await;
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "submitted", "access_kind": kind.as_str() }),
    )
    .await;
    match request_payload(&state, lead_id, auth.user_id, kind).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => internal(error, "load request"),
    }
}

pub(crate) const LEAD_NOTIFICATION_RECIPIENTS_SQL: &str = r#"WITH owner AS (
       SELECT u.id FROM leads l
       JOIN users u ON u.id = l.created_by
       WHERE l.id = $1 AND u.is_active AND u.role <> 'patient'
   ), managers AS (
       SELECT id FROM users WHERE is_active AND role = 'patient_manager'
   ), fallback AS (
       SELECT id FROM users
       WHERE is_active AND role = 'ceo'
         AND NOT EXISTS (SELECT 1 FROM owner)
         AND NOT EXISTS (SELECT 1 FROM managers)
   )
   SELECT id FROM owner
   UNION SELECT id FROM managers
   UNION SELECT id FROM fallback"#;

pub(super) async fn notify_lead_staff_once(
    state: &AppState,
    lead_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    entered_minor_birth_date: bool,
) {
    let stored: Result<Vec<(Uuid, Uuid)>, sqlx::Error> = async {
        let mut tx = state.db.begin().await?;
        let lead = sqlx::query_scalar::<_, Uuid>("SELECT id FROM leads WHERE id = $1 FOR UPDATE")
            .bind(lead_id)
            .fetch_optional(&mut *tx)
            .await?;
        if lead.is_none() {
            return Ok(Vec::new());
        }
        if kind == "lead_portal_minor" {
            let still_missing: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT ($2 OR {OWN_LOGIN_CLOSED_SQL}) AND {PORTAL_LEAD_SQL}
                    AND NOT EXISTS (SELECT 1 FROM lead_portal_access a
                        WHERE a.lead_id = l.id AND a.kind = 'guardian' AND a.revoked_at IS NULL)
                 FROM leads l WHERE l.id = $1",
            )))
            .bind(lead_id)
            .bind(entered_minor_birth_date)
            .fetch_one(&mut *tx)
            .await?;
            if !still_missing {
                return Ok(Vec::new());
            }
        }
        let notified: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM user_notifications
             WHERE entity_type = 'lead' AND entity_id = $1 AND kind = $2
               AND ($2 <> 'lead_portal_minor' OR created_at >= COALESCE((
                   SELECT max(a.revoked_at) FROM lead_portal_access a
                   WHERE a.lead_id = $1 AND a.kind = 'guardian'
               ), '-infinity'::timestamptz)))",
        )
        .bind(lead_id)
        .bind(kind)
        .fetch_one(&mut *tx)
        .await?;
        if notified {
            return Ok(Vec::new());
        }
        let recipients: Vec<Uuid> = sqlx::query_scalar(LEAD_NOTIFICATION_RECIPIENTS_SQL)
            .bind(lead_id)
            .fetch_all(&mut *tx)
            .await?;
        let mut stored = Vec::with_capacity(recipients.len());
        for recipient in recipients {
            let notification_id: Uuid = sqlx::query_scalar(
                "INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                 VALUES ($1, $2, $3, $4, 'lead', $5) RETURNING id",
            )
            .bind(recipient)
            .bind(kind)
            .bind(title)
            .bind(body)
            .bind(lead_id)
            .fetch_one(&mut *tx)
            .await?;
            stored.push((recipient, notification_id));
        }
        tx.commit().await?;
        Ok(stored)
    }
    .await;
    let stored = match stored {
        Ok(stored) => stored,
        Err(error) => {
            tracing::warn!(%error, %lead_id, kind, "store once-only lead portal notification");
            return;
        }
    };
    for (recipient, notification_id) in stored {
        crate::realtime::publish_notification_event(
            state,
            recipient,
            "notification.created",
            Some(notification_id),
            json!({ "entity_type": "lead", "entity_id": lead_id }),
        )
        .await;
    }
}

pub(crate) async fn notify_lead_staff(
    state: &AppState,
    lead_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
) {
    notify_lead_staff_with(state, lead_id, kind, title, body, None).await;
}

pub(crate) const DOCUMENTS_ADDED_NOTICE: &str = "lead_portal_documents_added";

pub(super) async fn notify_documents_added(state: &AppState, lead_id: Uuid) {
    let stored: Result<Vec<(Uuid, Uuid)>, sqlx::Error> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            r#"WITH recipients AS ({LEAD_NOTIFICATION_RECIPIENTS_SQL})
           INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
           SELECT r.id, $2, 'Lead added documents',
                  'The lead added documents to the sent request.', 'lead', $1
           FROM recipients r
           WHERE NOT EXISTS (
               SELECT 1 FROM user_notifications n
               WHERE n.user_id = r.id AND n.kind = $2 AND n.entity_type = 'lead'
                 AND n.entity_id = $1 AND NOT n.is_read
           )
           RETURNING user_id, id"#
        )))
        .bind(lead_id)
        .bind(DOCUMENTS_ADDED_NOTICE)
        .fetch_all(&state.db)
        .await;
    match stored {
        Ok(stored) => {
            for (recipient, notification_id) in stored {
                crate::realtime::publish_notification_event(
                    state,
                    recipient,
                    "notification.created",
                    Some(notification_id),
                    json!({ "entity_type": "lead", "entity_id": lead_id }),
                )
                .await;
            }
        }
        Err(error) => {
            tracing::warn!(%error, %lead_id, "store the documents-added notice");
        }
    }
}

pub(crate) async fn notify_lead_staff_with(
    state: &AppState,
    lead_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    params: Option<Value>,
) {
    let recipients: Vec<Uuid> = match sqlx::query_scalar(LEAD_NOTIFICATION_RECIPIENTS_SQL)
        .bind(lead_id)
        .fetch_all(&state.db)
        .await
    {
        Ok(ids) => ids,
        Err(error) => {
            tracing::warn!(%error, %lead_id, kind, "load lead portal notification recipients");
            return;
        }
    };
    for recipient in recipients {
        let inserted: Result<Uuid, _> = sqlx::query_scalar(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
               VALUES ($1, $2, $3, $4, 'lead', $5, $6)
               RETURNING id"#,
        )
        .bind(recipient)
        .bind(kind)
        .bind(title)
        .bind(body)
        .bind(lead_id)
        .bind(params.clone())
        .fetch_one(&state.db)
        .await;
        match inserted {
            Ok(notification_id) => {
                crate::realtime::publish_notification_event(
                    state,
                    recipient,
                    "notification.created",
                    Some(notification_id),
                    json!({ "entity_type": "lead", "entity_id": lead_id }),
                )
                .await;
            }
            Err(error) => {
                tracing::warn!(%error, %lead_id, kind, "store lead portal notification");
            }
        }
    }
}
