use super::*;

pub(crate) const MAX_FILE_SIZE: usize = 25 * 1024 * 1024;
pub(super) const UPLOAD_DIR: &str = "uploads/documents";

pub(super) fn normalize_seed_demo_storage_key(storage_key: &str) -> String {
    storage_key
        .trim_start_matches(['/', '\\'])
        .replace('\\', "/")
}

pub(super) fn pdf_escape_text(value: &str) -> String {
    let ascii_text = value
        .chars()
        .map(|ch| {
            if ch.is_ascii() && !ch.is_control() {
                ch
            } else if ch.is_whitespace() {
                ' '
            } else {
                '?'
            }
        })
        .collect::<String>();

    let mut escaped = String::with_capacity(ascii_text.len());
    for ch in ascii_text.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '(' => escaped.push_str("\\("),
            ')' => escaped.push_str("\\)"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

pub(super) fn build_seed_demo_pdf_bytes(title: &str, filename: &str, storage_key: &str) -> Vec<u8> {
    let title = pdf_escape_text(title);
    let filename = pdf_escape_text(filename);
    let storage_key = pdf_escape_text(storage_key);
    let content = format!(
        "BT\n/F1 18 Tf\n72 740 Td\n({title}) Tj\n/F1 11 Tf\n0 -28 Td\n(Demo seed document placeholder) Tj\n0 -18 Td\n(File: {filename}) Tj\n0 -18 Td\n(Storage: {storage_key}) Tj\nET\n"
    );

    let objects = vec![
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_string(),
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_string(),
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n".to_string(),
        "4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n".to_string(),
        format!(
            "5 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            content.len(),
            content
        ),
    ];

    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for object in objects {
        offsets.push(pdf.len());
        pdf.push_str(&object);
    }

    let xref_offset = pdf.len();
    pdf.push_str(&format!("xref\n0 {}\n", offsets.len() + 1));
    pdf.push_str("0000000000 65535 f \n");
    for offset in &offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        offsets.len() + 1,
        xref_offset
    ));
    pdf.into_bytes()
}

pub(super) fn build_seed_demo_text_bytes(
    title: &str,
    filename: &str,
    storage_key: &str,
) -> Vec<u8> {
    format!(
        "{title}\n\nThis is a generated placeholder for a seeded demo document.\nFile: {filename}\nStorage key: {storage_key}\n"
    )
    .into_bytes()
}

pub(super) fn build_seed_demo_document_bytes(
    storage_key: &str,
    mime_type: Option<&str>,
    original_filename: Option<&str>,
    auto_name: Option<&str>,
) -> Option<Vec<u8>> {
    let normalized_key = normalize_seed_demo_storage_key(storage_key);
    if !normalized_key.starts_with("demo/") {
        return None;
    }

    let fallback_filename = normalized_key
        .rsplit('/')
        .next()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("document");
    let filename = original_filename
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(fallback_filename);
    let title = auto_name
        .filter(|value| !value.trim().is_empty())
        .or_else(|| original_filename.filter(|value| !value.trim().is_empty()))
        .unwrap_or(filename);

    let is_pdf_mime = mime_type
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or(value)
                .trim()
                .eq_ignore_ascii_case("application/pdf")
        })
        .unwrap_or(false);
    let is_pdf_name = filename.to_ascii_lowercase().ends_with(".pdf")
        || normalized_key.to_ascii_lowercase().ends_with(".pdf");

    Some(if is_pdf_mime || is_pdf_name {
        build_seed_demo_pdf_bytes(title, filename, &normalized_key)
    } else {
        build_seed_demo_text_bytes(title, filename, &normalized_key)
    })
}

pub(crate) fn seal_document_bytes(data: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>, String> {
    if std::env::var("GMED_DOCUMENT_ENCRYPTION_DISABLED")
        .ok()
        .is_some_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
    {
        return Ok(std::borrow::Cow::Borrowed(data));
    }
    let Some(registry) = crate::crypto::shared_registry() else {
        return Err("document key registry is not installed".to_string());
    };
    registry
        .seal_blob(data)
        .map(std::borrow::Cow::Owned)
        .map_err(|error| format!("seal document blob: {error}"))
}

pub async fn backfill_document_content_hashes(
    db: &gmed_db::DbPool,
    limit: i64,
) -> Result<(u64, u64), sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, storage_key FROM documents
          WHERE content_sha256 IS NULL AND NOT content_sha256_unreadable
            AND file_deleted_at IS NULL
            AND NULLIF(BTRIM(storage_key), '') IS NOT NULL
          ORDER BY created_at DESC
          LIMIT $1",
    )
    .bind(limit)
    .fetch_all(db)
    .await?;
    let scanned = rows.len() as u64;
    let mut filled = 0_u64;
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let storage_key: String = row.try_get("storage_key")?;
        let hash = match resolve_safe_upload_path(&storage_key) {
            Ok(path) => match tokio::fs::read(&path).await {
                Ok(bytes) => tokio::task::spawn_blocking(move || {
                    open_document_bytes(bytes)
                        .map(|data| crate::routes::lead_portal_intake::content_sha256(&data))
                })
                .await
                .ok()
                .and_then(Result::ok),
                Err(_) => None,
            },
            Err(_) => None,
        };
        match hash {
            Some(hash) => {
                sqlx::query(
                    "UPDATE documents SET content_sha256 = $2 WHERE id = $1 AND content_sha256 IS NULL",
                )
                .bind(id)
                .bind(hash)
                .execute(db)
                .await?;
                filled += 1;
            }
            None => {
                sqlx::query("UPDATE documents SET content_sha256_unreadable = true WHERE id = $1")
                    .bind(id)
                    .execute(db)
                    .await?;
            }
        }
    }
    Ok((scanned, filled))
}

pub(crate) fn open_document_bytes(bytes: Vec<u8>) -> Result<Vec<u8>, std::io::Error> {
    if !crate::crypto::is_sealed_blob_prefix(&bytes) && !crate::crypto::require_encrypted_blobs() {
        return Ok(bytes);
    }
    let registry = crate::crypto::shared_registry()
        .ok_or_else(|| std::io::Error::other("document key registry is not installed"))?;
    registry
        .open_blob(&bytes)
        .map_err(|error| std::io::Error::other(format!("open document blob: {error}")))
}

pub(super) fn resolve_safe_upload_path(
    storage_key: &str,
) -> Result<std::path::PathBuf, std::io::Error> {
    let trimmed = storage_key.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('\0')
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "unsafe document storage key",
        ));
    }
    let mut components = FsPath::new(trimmed).components();
    match (components.next(), components.next()) {
        (Some(std::path::Component::Normal(_)), None) => Ok(FsPath::new(UPLOAD_DIR).join(trimmed)),
        _ => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "unsafe document storage key",
        )),
    }
}

pub(super) fn write_sealed_document_private(path: &FsPath, bytes: &[u8]) -> std::io::Result<()> {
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

pub(crate) async fn read_document_storage_bytes(
    document_id: Uuid,
    storage_key: &str,
    mime_type: Option<&str>,
    original_filename: Option<&str>,
    auto_name: Option<&str>,
) -> Result<Vec<u8>, std::io::Error> {
    let path = match resolve_safe_upload_path(storage_key) {
        Ok(path) => path,
        Err(error) => {
            if let Some(data) =
                build_seed_demo_document_bytes(storage_key, mime_type, original_filename, auto_name)
            {
                let normalized_key = normalize_seed_demo_storage_key(storage_key);
                tracing::warn!(
                    document_id = %document_id,
                    storage_key = %normalized_key,
                    "using generated seeded demo document placeholder"
                );
                return Ok(data);
            }
            return Err(error);
        }
    };
    match tokio::fs::read(&path).await {
        Ok(data) => tokio::task::spawn_blocking(move || open_document_bytes(data))
            .await
            .map_err(std::io::Error::other)
            .and_then(|res| res),
        Err(error) => {
            if let Some(data) =
                build_seed_demo_document_bytes(storage_key, mime_type, original_filename, auto_name)
            {
                let normalized_key = normalize_seed_demo_storage_key(storage_key);
                tracing::warn!(
                    document_id = %document_id,
                    storage_key = %normalized_key,
                    error = %error,
                    "using generated seeded demo document placeholder"
                );
                Ok(data)
            } else {
                Err(error)
            }
        }
    }
}

pub(super) async fn spawn_pdf_build<T, F>(task_name: &'static str, f: F) -> Result<T, &'static str>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, &'static str> + Send + 'static,
{
    match tokio::task::spawn_blocking(f).await {
        Ok(result) => result,
        Err(error) => {
            tracing::error!(error = %error, task = task_name, "PDF generation worker task failed");
            Err("Failed to generate PDF")
        }
    }
}

pub(crate) struct StagedDocumentDelete {
    pub(super) original_path: PathBuf,
    pub(super) staged_path: PathBuf,
}

pub(super) struct ReplacementDocumentVersion {
    pub(super) document_id: Uuid,
    pub(super) version_root_document_id: Uuid,
    pub(super) version_number: i32,
}

pub(super) struct DocumentShareInsert<'a> {
    pub(super) document_id: Uuid,
    pub(super) auth_user_id: Uuid,
    pub(super) shared_with_provider_id: Option<Uuid>,
    pub(super) shared_with_user_id: Option<Uuid>,
    pub(super) channel: &'a str,
    pub(super) requires_confirmation: bool,
    pub(super) message: Option<&'a str>,
}

pub(crate) struct NewStoredDocument<'a> {
    pub(crate) document_id: Option<Uuid>,
    pub(crate) document_number: Option<&'a str>,
    pub(crate) patient_id: Option<Uuid>,
    pub(crate) lead_id: Option<Uuid>,
    pub(crate) order_id: Option<Uuid>,
    pub(crate) appointment_id: Option<Uuid>,
    pub(crate) auto_name: &'a str,
    pub(crate) original_filename: &'a str,
    pub(crate) art: &'a str,
    pub(crate) category: Option<&'a str>,
    pub(crate) status: &'a str,
    pub(crate) visibility: &'a str,
    pub(crate) is_medical: bool,
    pub(crate) mime_type: &'a str,
    pub(crate) klinik: Option<&'a str>,
    pub(crate) ursprung: Option<&'a str>,
    pub(crate) notes: Option<&'a str>,
    pub(crate) document_direction: Option<&'a str>,
    pub(crate) document_variant: Option<&'a str>,
    pub(crate) document_language: Option<&'a str>,
    pub(crate) access_category: Option<&'a str>,
    pub(crate) medical_specialty: Option<&'a str>,
    pub(crate) document_date: Option<NaiveDate>,
    pub(crate) source_person: Option<&'a str>,
    pub(crate) source_institution: Option<&'a str>,
    pub(crate) addressee_person: Option<&'a str>,
    pub(crate) addressee_institution: Option<&'a str>,
    pub(crate) financial_status: Option<&'a str>,
    pub(crate) payment_due_date: Option<NaiveDate>,
    pub(crate) payment_date: Option<NaiveDate>,
    pub(crate) payment_method: Option<&'a str>,
    pub(crate) generated_template_id: Option<&'a str>,
    pub(crate) generated_bindings: Option<&'a Value>,
    pub(crate) generated_manual_text: Option<&'a str>,
    pub(crate) version_root_document_id: Option<Uuid>,
    pub(crate) replaces_document_id: Option<Uuid>,
    pub(crate) version_number: i32,
    pub(crate) uploaded_by: Uuid,
}

pub(super) struct GeneratedProviderDocumentResult {
    pub(super) id: Uuid,
    pub(super) document_number: String,
    pub(super) auto_name: String,
    pub(super) original_filename: String,
    pub(super) mime_type: &'static str,
    pub(super) file_size: i64,
    pub(super) language: String,
    pub(super) generated_template_id: String,
    pub(super) version_root_document_id: Uuid,
    pub(super) replaces_document_id: Option<Uuid>,
    pub(super) version_number: i32,
    pub(super) preview_html: String,
}

pub(super) struct PortalReleaseResult {
    pub(super) document_id: Uuid,
    pub(super) patient_id: Uuid,
    pub(super) visibility: &'static str,
    pub(super) recipient_count: usize,
    pub(super) created_share_count: usize,
    pub(super) requires_confirmation: bool,
}

#[derive(Default)]
pub(crate) struct AutoPreparationDocumentSendResult {
    pub(crate) template_count: usize,
    pub(crate) generated_document_count: usize,
    pub(crate) reused_document_count: usize,
    pub(crate) portal_release_count: usize,
    pub(crate) marked_sent: bool,
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

pub(super) fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub(super) fn legacy_translation_file_extension(file_name: &str) -> Option<&str> {
    let rest = file_name.strip_prefix("translation-")?;
    let (stem, extension) = rest.rsplit_once('.')?;
    let (id, language) = stem.split_once('-')?;
    let technical = id.len() == 32
        && id.chars().all(|c| c.is_ascii_hexdigit())
        && (2..=8).contains(&language.len())
        && language.chars().all(|c| c.is_ascii_alphabetic());
    (technical && matches!(extension, "txt" | "pdf")).then_some(extension)
}

pub(crate) fn display_document_file_name(file_name: &str, auto_name: &str) -> String {
    match legacy_translation_file_extension(file_name) {
        Some(extension) if !auto_name.trim().is_empty() => {
            generated_document_file_name(auto_name, extension)
        }
        _ => file_name.to_string(),
    }
}

pub(crate) fn display_original_filename(
    file_name: Option<String>,
    auto_name: &str,
) -> Option<String> {
    file_name.map(|name| display_document_file_name(&name, auto_name))
}

pub(super) fn generated_document_file_name(name: &str, extension: &str) -> String {
    let stem = name
        .split(|c: char| !(c.is_alphanumeric() || c == '.' || c == '-'))
        .map(|word| word.trim_matches(['.', '-']))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    if stem.is_empty() {
        format!("Dokument.{extension}")
    } else {
        format!("{stem}.{extension}")
    }
}

pub(super) const MAX_STORAGE_EXTENSION_BYTES: usize = 16;

pub(super) fn compact_storage_filename(name: &str, max_len: usize) -> String {
    fn take_bytes(value: &str, max_bytes: usize) -> &str {
        let mut end = 0;
        for (index, ch) in value.char_indices() {
            if index + ch.len_utf8() > max_bytes {
                break;
            }
            end = index + ch.len_utf8();
        }
        &value[..end]
    }

    let sanitized = sanitize_filename(name);
    if sanitized.len() <= max_len {
        return sanitized;
    }

    let (stem, extension) = match sanitized.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && !extension.is_empty()
                && extension.len() <= MAX_STORAGE_EXTENSION_BYTES
                && extension.len() < max_len =>
        {
            (stem, Some(extension))
        }
        _ => (sanitized.as_str(), None),
    };

    let reserved = extension.map(|value| value.len() + 1).unwrap_or(0);
    let truncated_stem = take_bytes(stem, max_len.saturating_sub(reserved));
    let truncated_stem = if truncated_stem.is_empty() {
        "document"
    } else {
        truncated_stem
    };

    match extension {
        Some(extension) => format!("{truncated_stem}.{extension}"),
        None => truncated_stem.to_string(),
    }
}

pub(super) fn normalized_document_hint_source(parts: &[Option<&str>]) -> String {
    parts
        .iter()
        .flatten()
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn contains_any_keyword(haystack: &str, keywords: &[&str]) -> bool {
    keywords.iter().any(|keyword| haystack.contains(keyword))
}

pub(super) fn build_document_classification_suggestion(
    art: &'static str,
    category: &'static str,
    is_medical: bool,
    confidence: &'static str,
    rationale: &'static str,
) -> serde_json::Value {
    json!({
        "art": art,
        "category": category,
        "is_medical": is_medical,
        "confidence": confidence,
        "rationale": rationale,
    })
}

pub(super) fn suggest_document_classification(
    original_filename: Option<&str>,
    auto_name: Option<&str>,
    mime_type: Option<&str>,
    ursprung: Option<&str>,
    notes: Option<&str>,
) -> Option<serde_json::Value> {
    let hint_source = normalized_document_hint_source(&[
        original_filename,
        auto_name,
        mime_type,
        ursprung,
        notes,
    ]);

    if hint_source.is_empty() {
        return None;
    }

    if contains_any_keyword(
        &hint_source,
        &[
            "passport",
            "reisepass",
            "ausweis",
            "identity",
            "idcard",
            "id_card",
        ],
    ) {
        return Some(build_document_classification_suggestion(
            "passport_scan",
            "identity",
            false,
            "high",
            "Filename or notes indicate an identity or passport document.",
        ));
    }

    if contains_any_keyword(
        &hint_source,
        &[
            "consent",
            "einverstaendnis",
            "einverständnis",
            "gdpr",
            "privacy release",
        ],
    ) {
        return Some(build_document_classification_suggestion(
            "consent_form",
            "consent",
            false,
            "high",
            "Filename or notes indicate a consent or release form.",
        ));
    }

    if contains_any_keyword(
        &hint_source,
        &[
            "payment proof",
            "payment_proof",
            "zahlungsnachweis",
            "receipt",
            "quittung",
        ],
    ) {
        return Some(build_document_classification_suggestion(
            "payment_proof",
            "finance",
            false,
            "high",
            "Filename or notes indicate a payment receipt or proof.",
        ));
    }

    if contains_any_keyword(
        &hint_source,
        &["invoice", "rechnung", "bill", "kostenvoranschlag", "quote"],
    ) {
        return Some(build_document_classification_suggestion(
            "invoice_document",
            "finance",
            false,
            "high",
            "Filename or notes indicate billing or quote paperwork.",
        ));
    }

    if contains_any_keyword(
        &hint_source,
        &[
            "insurance",
            "versicherung",
            "aok",
            "tk",
            "allianz",
            "policy",
            "coverage",
        ],
    ) {
        return Some(build_document_classification_suggestion(
            "insurance_document",
            "insurance",
            false,
            "medium",
            "Filename or notes indicate insurance paperwork.",
        ));
    }

    if contains_any_keyword(
        &hint_source,
        &[
            "arztbrief",
            "doctor letter",
            "discharge",
            "entlass",
            "epicrisis",
        ],
    ) {
        return Some(build_document_classification_suggestion(
            "arztbrief",
            "medical",
            true,
            "high",
            "Filename or notes indicate a doctor letter or discharge summary.",
        ));
    }

    if contains_any_keyword(
        &hint_source,
        &[
            "mri",
            "ct",
            "radiology",
            "xray",
            "x-ray",
            "ultrasound",
            "sono",
        ],
    ) {
        return Some(build_document_classification_suggestion(
            "imaging_report",
            "medical",
            true,
            "medium",
            "Filename or notes indicate imaging or radiology findings.",
        ));
    }

    if contains_any_keyword(
        &hint_source,
        &[
            "befund",
            "report",
            "lab",
            "labor",
            "pathology",
            "histology",
            "findings",
        ],
    ) {
        return Some(build_document_classification_suggestion(
            "medical_report",
            "medical",
            true,
            "medium",
            "Filename or notes indicate a medical report or findings sheet.",
        ));
    }

    if contains_any_keyword(
        &hint_source,
        &["medication", "medikament", "prescription", "rx", "rezept"],
    ) {
        return Some(build_document_classification_suggestion(
            "medication_list",
            "medical",
            true,
            "medium",
            "Filename or notes indicate medication or prescription content.",
        ));
    }

    if contains_any_keyword(
        &hint_source,
        &["contract", "vertrag", "agreement", "consignment"],
    ) {
        return Some(build_document_classification_suggestion(
            "contract_document",
            "administrative",
            false,
            "medium",
            "Filename or notes indicate contractual paperwork.",
        ));
    }

    None
}

pub(super) const UNSPECIFIC_DOCUMENT_ARTS: &[&str] = &[
    "",
    "document",
    "uploaded_document",
    "patient_upload",
    "patient_general_upload",
    "patient_medical_upload",
    "patient_admin_upload",
    "patient_correspondence_upload",
    "patient_analysis_upload",
    "patient_conclusion_upload",
    "patient_invoice_upload",
    "patient_translation_upload",
];

pub(super) fn document_needs_categorization(art: Option<&str>, category: Option<&str>) -> bool {
    let art = art.unwrap_or_default().trim().to_lowercase();
    let category = category.unwrap_or_default().trim().to_lowercase();

    category.is_empty()
        || category == "portal_upload"
        || UNSPECIFIC_DOCUMENT_ARTS.contains(&art.as_str())
}

pub(super) fn classified_document_art(art: String, category: Option<&str>) -> String {
    let current = art.trim().to_lowercase();
    if current.is_empty() || !UNSPECIFIC_DOCUMENT_ARTS.contains(&current.as_str()) {
        return art;
    }
    match category
        .map(str::trim)
        .filter(|category| !category.is_empty())
        .map(str::to_lowercase)
    {
        Some(category) if category != "portal_upload" => category,
        _ => art,
    }
}

pub(super) fn is_interpreter_review_document(
    uploaded_by_role: Option<&str>,
    ursprung: Option<&str>,
    status: Option<&str>,
) -> bool {
    matches!(uploaded_by_role, Some("interpreter"))
        && matches!(ursprung, Some("interpreter_upload"))
        && matches!(status, Some("draft"))
}

pub(super) fn is_document_intake_queue_candidate(row: &sqlx::postgres::PgRow) -> bool {
    let art = row.try_get::<Option<String>, _>("art").unwrap_or_default();
    let category = row
        .try_get::<Option<String>, _>("category")
        .unwrap_or_default();
    let ursprung = row
        .try_get::<Option<String>, _>("ursprung")
        .unwrap_or_default();
    let status = row
        .try_get::<Option<String>, _>("status")
        .unwrap_or_default();
    let uploaded_by_role = row
        .try_get::<Option<String>, _>("uploaded_by_role")
        .unwrap_or_default();

    (matches!(ursprung.as_deref(), Some("manual_intake"))
        && matches!(status.as_deref(), Some("draft")))
        || document_needs_categorization(art.as_deref(), category.as_deref())
        || is_interpreter_review_document(
            uploaded_by_role.as_deref(),
            ursprung.as_deref(),
            status.as_deref(),
        )
}

pub(super) fn classification_suggestion_art(value: &Value) -> Option<&str> {
    value.get("art").and_then(Value::as_str)
}

pub(super) fn classification_suggestion_category(value: &Value) -> Option<&str> {
    value.get("category").and_then(Value::as_str)
}

pub(super) fn classification_suggestion_is_medical(value: &Value) -> Option<bool> {
    value.get("is_medical").and_then(Value::as_bool)
}

pub(super) fn document_classification_keys(category: Option<&str>, art: &str) -> Vec<String> {
    [category.unwrap_or_default(), art]
        .into_iter()
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty())
        .collect()
}

pub(super) async fn validate_medical_specialty(
    state: &AppState,
    specialty: Option<&str>,
) -> Result<(), axum::response::Response> {
    let Some(specialty) = specialty else {
        return Ok(());
    };
    let known = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM ref_document_categories
               WHERE id = $1 AND parent_id = 'medical' AND level = 'subcategory'
           )"#,
    )
    .bind(specialty)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, "load medical specialty");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate medical specialty",
        )
    })?;
    if known {
        Ok(())
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown medical specialty",
        ))
    }
}

/// The one code of a document type for any spelling it is known under (`document_type_spellings`).
/// The database brings every stored type to it; a write reads it first so that the rules on the
/// type see what will be stored.
pub(super) async fn canonical_document_art(
    state: &AppState,
    art: String,
) -> Result<String, axum::response::Response> {
    sqlx::query_scalar::<_, String>("SELECT canonical_document_type($1)")
        .bind(&art)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "load document type spelling");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate document classification",
            )
        })
}

pub(super) async fn document_classification_is_medical(
    state: &AppState,
    category: Option<&str>,
    art: &str,
) -> Result<bool, axum::response::Response> {
    let keys = document_classification_keys(category, art);
    if keys.is_empty() {
        return Ok(false);
    }
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM ref_document_categories
               WHERE is_medical
                 AND lower(id) = ANY($1)
           ) OR EXISTS(
               SELECT 1
               FROM document_types
               WHERE is_medical
                 AND code = canonical_document_type($2)
           )"#,
    )
    .bind(&keys)
    .bind(art)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, "load medical document classification");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate document classification",
        )
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MedicalClassification {
    pub(super) is_medical: bool,
    pub(super) access_category: Option<String>,
    pub(super) enforced: bool,
}

impl MedicalClassification {
    /// The medical flag and the access category never disagree (data check G04): a medical
    /// document is stored under "medical", and any other document takes the category of its type.
    pub(super) fn reconciled(
        mut self,
        category: Option<&str>,
        art: &str,
        visibility: &str,
    ) -> Self {
        match (self.is_medical, self.access_category.as_deref()) {
            (true, Some(stored)) if stored != "medical" => {
                self.access_category = Some("medical".to_string());
            }
            (false, Some("medical")) => {
                self.access_category = Some(
                    infer_document_access_category(category, art, false, visibility).to_string(),
                );
            }
            _ => {}
        }
        self
    }
}

pub(super) fn enforce_medical_classification(
    medical_classification: bool,
    is_medical: bool,
    access_category: Option<&str>,
) -> MedicalClassification {
    if medical_classification && (!is_medical || access_category != Some("medical")) {
        MedicalClassification {
            is_medical: true,
            access_category: Some("medical".to_string()),
            enforced: true,
        }
    } else {
        MedicalClassification {
            is_medical,
            access_category: access_category.map(str::to_string),
            enforced: false,
        }
    }
}

pub(super) fn medical_classification_audit_event(
    actor: Uuid,
    document_id: Uuid,
    category: Option<&str>,
    art: &str,
    requested_is_medical: bool,
    requested_access_category: Option<&str>,
    source: &str,
) -> audit::AuditEvent {
    let mut event = audit::domain_diff_event(
        "enforce_medical_document_classification",
        Some(actor),
        "document",
        Some(document_id),
        json!({
            "is_medical": requested_is_medical,
            "access_category": requested_access_category,
        }),
        json!({ "is_medical": true, "access_category": "medical" }),
    );
    event.context = json!({
        "category": category,
        "art": art,
        "source": source,
        "reason": "medical_document_classification",
    });
    event
}

#[cfg(test)]
mod gwg_identity_copy_tests {
    use super::{Role, gwg_identity_copy_closed_to_role};

    #[test]
    fn the_concierge_does_not_open_the_payers_or_a_representatives_copies() {
        for art in [
            "payer_identity",
            "payer_funds_proof",
            "representative_identity",
            "representative_authority",
        ] {
            assert!(gwg_identity_copy_closed_to_role(Role::Concierge, Some(art)));
            assert!(!gwg_identity_copy_closed_to_role(
                Role::PatientManager,
                Some(art)
            ));
        }
        assert!(!gwg_identity_copy_closed_to_role(
            Role::Concierge,
            Some("identity")
        ));
        assert!(!gwg_identity_copy_closed_to_role(Role::Concierge, None));
    }

    #[test]
    fn the_concierge_does_not_open_the_papers_of_a_medical_visit() {
        use super::{
            appointment_confirmation_closed_to_role as confirmation_closed,
            medical_appointment_document_closed_to_role as visit_paper_closed,
        };
        let confirmation = Some("appointment_confirmation");
        assert!(confirmation_closed(Role::Concierge, confirmation, None));
        assert!(confirmation_closed(Role::Concierge, None, confirmation));
        assert!(confirmation_closed(
            Role::Concierge,
            Some(" appointment_confirmation "),
            None
        ));
        for open in [
            "administrative_appointment_confirmation",
            "visa_invitation",
            "general",
        ] {
            assert!(
                !confirmation_closed(Role::Concierge, Some(open), Some(open)),
                "{open}"
            );
        }
        assert!(!confirmation_closed(Role::Concierge, None, None));

        assert!(visit_paper_closed(Role::Concierge, true, Some("medical")));
        // The type was not read: a bound document stays closed.
        assert!(visit_paper_closed(Role::Concierge, true, None));
        assert!(!visit_paper_closed(
            Role::Concierge,
            true,
            Some("non_medical")
        ));
        assert!(!visit_paper_closed(Role::Concierge, true, Some("internal")));
        assert!(!visit_paper_closed(Role::Concierge, false, None));
        assert!(!visit_paper_closed(Role::Concierge, false, Some("medical")));

        for role in [
            Role::Ceo,
            Role::PatientManager,
            Role::Billing,
            Role::Interpreter,
            Role::CeoAssistant,
        ] {
            assert!(!confirmation_closed(role, confirmation, confirmation));
            assert!(!visit_paper_closed(role, true, Some("medical")));
            assert!(!visit_paper_closed(role, true, None));
        }
    }

    #[test]
    fn billing_does_not_open_the_proofs_of_the_source_of_funds() {
        use super::funds_evidence_closed_to_role;
        for art in [
            "self_funds_proof",
            "payer_funds_proof",
            "aml_asset_origin_evidence",
            " self_funds_proof ",
        ] {
            assert!(
                funds_evidence_closed_to_role(Role::Billing, Some(art)),
                "{art}"
            );
            for role in [
                Role::Ceo,
                Role::PatientManager,
                Role::CeoAssistant,
                Role::Sales,
            ] {
                assert!(!funds_evidence_closed_to_role(role, Some(art)), "{art}");
            }
        }
        for art in [
            "passport_scan",
            "identity",
            "payer_identity",
            "invoice_document",
        ] {
            assert!(
                !funds_evidence_closed_to_role(Role::Billing, Some(art)),
                "{art}"
            );
        }
        assert!(!funds_evidence_closed_to_role(Role::Billing, None));
    }

    #[test]
    fn concierge_does_not_open_asset_origin_evidence_or_aml_papers() {
        use super::{funds_evidence_closed_to_role, is_aml_paper_parts};
        for art in [
            "self_funds_proof",
            "payer_funds_proof",
            "aml_asset_origin_evidence",
        ] {
            assert!(
                funds_evidence_closed_to_role(Role::Concierge, Some(art)),
                "{art}"
            );
        }
        assert!(is_aml_paper_parts(
            Some("compliance_aml"),
            Some("enhanced_due_diligence"),
            None
        ));
        assert!(is_aml_paper_parts(
            Some("compliance_aml"),
            Some("aml_asset_origin_evidence"),
            None
        ));
        assert!(is_aml_paper_parts(None, Some("gwg_legal_entity"), None));
        assert!(is_aml_paper_parts(
            None,
            Some("document"),
            Some("enhanced_due_diligence")
        ));
        assert!(!is_aml_paper_parts(
            Some("identity"),
            Some("passport_scan"),
            None
        ));
    }
}

#[cfg(test)]
mod storage_filename_tests {
    use super::compact_storage_filename;

    #[test]
    fn the_stored_name_stays_within_the_byte_limit() {
        let cjk = format!("{}.pdf", "診".repeat(120));
        let early_dot = format!("Dr. {}", "Ш".repeat(190));
        let long_ascii_tail = format!("a.{}", "b".repeat(198));
        for name in [cjk.as_str(), early_dot.as_str(), long_ascii_tail.as_str()] {
            let compact = compact_storage_filename(name, 96);
            assert!(compact.len() <= 96, "{} bytes: {compact}", compact.len());
            assert!(!compact.is_empty());
        }
        let cjk = compact_storage_filename(&cjk, 96);
        assert!(cjk.ends_with(".pdf"), "{cjk}");
    }

    #[test]
    fn short_names_and_extensions_stay_as_they_are() {
        assert_eq!(
            compact_storage_filename("Befund 12.03.2024.pdf", 96),
            "Befund_12.03.2024.pdf"
        );
        let long = format!("{}.jpeg", "x".repeat(150));
        let compact = compact_storage_filename(&long, 96);
        assert_eq!(compact.len(), 96);
        assert!(compact.ends_with(".jpeg"));
    }
}

#[cfg(test)]
mod qa_2026_10_11_document_tests {
    use super::*;

    #[test]
    fn a_child_is_named_without_salutation() {
        let today = crate::app_time::today();
        let child = DocPartyBlock {
            name: "Emma Dornbusch".into(),
            salutation: Some("Frau".into()),
            birth_date: today.checked_sub_months(chrono::Months::new(9 * 12)),
            ..DocPartyBlock::default()
        };
        assert_eq!(child.name_with_salutation(), "Emma Dornbusch");
        assert_eq!(child.name_with_salutation_declined(), "Emma Dornbusch");
        assert_eq!(cost_coverage_party_accusative(&child), "Emma Dornbusch");
        assert_eq!(appointment_patient_noun(&child).0, "die Patientin");
        let adult = DocPartyBlock {
            name: "Karin Weißdorn".into(),
            salutation: Some("Frau".into()),
            birth_date: NaiveDate::from_ymd_opt(1970, 5, 5),
            ..DocPartyBlock::default()
        };
        assert_eq!(adult.name_with_salutation(), "Frau Karin Weißdorn");
        let boy = DocPartyBlock {
            name: "Felix Dornbusch".into(),
            salutation: Some("Herr".into()),
            birth_date: today.checked_sub_months(chrono::Months::new(17 * 12)),
            ..DocPartyBlock::default()
        };
        assert_eq!(boy.name_with_salutation_declined(), "Felix Dornbusch");
    }

    #[test]
    fn a_chosen_category_classifies_a_generic_upload() {
        assert_eq!(
            classified_document_art("patient_upload".into(), Some("personal_passport")),
            "personal_passport"
        );
        assert_eq!(
            classified_document_art("Document".into(), Some(" Medical_Befund ")),
            "medical_befund"
        );
        assert_eq!(
            classified_document_art("arztbrief".into(), Some("medical_kardio")),
            "arztbrief"
        );
        assert_eq!(
            classified_document_art("patient_upload".into(), Some("portal_upload")),
            "patient_upload"
        );
        assert_eq!(
            classified_document_art("patient_upload".into(), None),
            "patient_upload"
        );
        assert_eq!(classified_document_art(String::new(), Some("identity")), "");
        assert!(!document_needs_categorization(
            Some(&classified_document_art(
                "patient_upload".into(),
                Some("identity")
            )),
            Some("identity")
        ));
    }

    #[test]
    fn lead_only_templates_are_known_templates() {
        for id in LEAD_ONLY_DOCUMENT_TEMPLATES {
            assert!(
                DOCUMENT_TEMPLATES.iter().any(|template| template.id == *id),
                "{id}"
            );
        }
        assert!(!LEAD_ONLY_DOCUMENT_TEMPLATES.contains(&"enhanced_due_diligence"));
        assert!(uses_business_document_number("single_order"));
        assert!(!uses_business_document_number("confidentiality_release"));
    }

    #[test]
    fn countries_print_by_their_german_names() {
        assert_eq!(
            german_country_names(Some("DE")).as_deref(),
            Some("Deutschland")
        );
        assert_eq!(
            german_country_names(Some("DE, UA")).as_deref(),
            Some("Deutschland, Ukraine")
        );
        assert_eq!(german_country_names(Some(" ")), None);
        assert_eq!(german_country_names(None), None);
    }
}

#[cfg(test)]
mod medical_classification_tests {
    use super::*;

    #[test]
    fn category_and_type_are_looked_up_by_their_trimmed_lower_case_keys() {
        assert_eq!(
            document_classification_keys(Some(" Medical_Arztbrief "), "Arztbrief"),
            vec!["medical_arztbrief".to_string(), "arztbrief".to_string()]
        );
        assert_eq!(
            document_classification_keys(None, "lab_analysis"),
            vec!["lab_analysis".to_string()]
        );
        assert!(document_classification_keys(Some("  "), "").is_empty());
    }

    #[test]
    fn a_medical_classification_is_stored_as_medical_data() {
        for (is_medical, access_category) in [
            (false, None),
            (false, Some("internal")),
            (true, Some("patient")),
            (false, Some("medical")),
        ] {
            assert_eq!(
                enforce_medical_classification(true, is_medical, access_category),
                MedicalClassification {
                    is_medical: true,
                    access_category: Some("medical".to_string()),
                    enforced: true,
                },
                "{is_medical} {access_category:?}"
            );
        }
        assert_eq!(
            enforce_medical_classification(true, true, Some("medical")),
            MedicalClassification {
                is_medical: true,
                access_category: Some("medical".to_string()),
                enforced: false,
            }
        );
    }

    #[test]
    fn the_flag_and_the_access_category_never_disagree() {
        let payment = enforce_medical_classification(false, false, Some("medical")).reconciled(
            Some("finance_payment_proof"),
            "finance_payment_proof",
            "internal",
        );
        assert_eq!(
            (payment.is_medical, payment.access_category.as_deref()),
            (false, Some("financial"))
        );
        let note = enforce_medical_classification(false, false, Some("medical"))
            .reconciled(None, "note", "internal");
        assert_eq!(note.access_category.as_deref(), Some("internal"));
        let marked = enforce_medical_classification(false, true, Some("patient")).reconciled(
            None,
            "note",
            "patient_visible",
        );
        assert_eq!(
            (marked.is_medical, marked.access_category.as_deref()),
            (true, Some("medical"))
        );
        let kept = enforce_medical_classification(false, false, Some("financial"))
            .reconciled(None, "note", "internal");
        assert_eq!(kept.access_category.as_deref(), Some("financial"));
        let unset =
            enforce_medical_classification(false, false, None).reconciled(None, "note", "internal");
        assert_eq!(unset.access_category, None);
    }

    #[test]
    fn other_documents_keep_what_the_write_sent() {
        for (is_medical, access_category) in [
            (false, Some("internal")),
            (true, Some("medical")),
            (true, None),
            (false, None),
        ] {
            assert_eq!(
                enforce_medical_classification(false, is_medical, access_category),
                MedicalClassification {
                    is_medical,
                    access_category: access_category.map(str::to_string),
                    enforced: false,
                }
            );
        }
    }
}

pub(super) const IDENTITY_DOCUMENT_CODES: &[&str] = &[
    "identity",
    "personal",
    "passport",
    "passport_scan",
    "personal_passport",
    "personal_residence_permit",
    "personal_birth_certificate",
    "residence_permit",
    "birth_certificate",
    "id_card",
    "identity_card",
];

pub(super) fn is_identity_document_classification(art: &str, category: Option<&str>) -> bool {
    let code = |value: &str| value.trim().to_lowercase();
    let art_code = code(art);
    let category_code = category.map(code).unwrap_or_default();
    (IDENTITY_DOCUMENT_CODES.contains(&art_code.as_str())
        || IDENTITY_DOCUMENT_CODES.contains(&category_code.as_str()))
        && !document_fields_imply_medical(&art_code, None)
}

pub(super) fn document_fields_imply_medical(art: &str, category: Option<&str>) -> bool {
    let searchable = format!(
        "{} {}",
        art.trim().to_lowercase(),
        category.unwrap_or_default().trim().to_lowercase()
    );

    searchable.contains("medical")
        || searchable.contains("arztbrief")
        || searchable.contains("befund")
        || searchable.contains("report")
        || searchable.contains("imaging")
        || searchable.contains("radiology")
        || searchable.contains("medication")
        || searchable.contains("prescription")
        || searchable.contains("discharge")
        || searchable.contains("epicrisis")
}

pub(crate) async fn persist_document_file(
    state: &AppState,
    data: &[u8],
    input: &NewStoredDocument<'_>,
) -> Result<(Uuid, i64, String, String), axum::response::Response> {
    if let Some(replaced) = input.replaces_document_id {
        ensure_no_active_signature_request(state, replaced).await?;
    }
    let document_id = input.document_id.unwrap_or_else(Uuid::new_v4);
    let medical = enforce_medical_classification(
        document_classification_is_medical(state, input.category, input.art).await?
            || input.medical_specialty.is_some(),
        input.is_medical,
        input.access_category,
    )
    .reconciled(input.category, input.art, input.visibility);
    let mut contract_tx = if matches!(
        input.generated_template_id,
        Some("framework_contract" | "single_order")
    ) {
        let mut tx = state.db.begin().await.map_err(|error| {
            tracing::error!(error = %error, "begin contract document identity check");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to check representatives",
            )
        })?;
        let missing = crate::routes::lead_representatives::contract_subject_details_missing(
            &mut tx, input.lead_id, input.patient_id, input.order_id,
        ).await.map_err(|error| {
            tracing::error!(error = %error, "check representatives before storing contract document");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to check representatives")
        })?;
        if !missing.is_empty() {
            return Err(crate::routes::lead_representatives::contract_details_incomplete(&missing));
        }
        Some(tx)
    } else {
        None
    };
    let original_filename = if input.original_filename.trim().is_empty() {
        "document.bin".to_string()
    } else {
        input.original_filename.trim().to_string()
    };
    let compact_filename = compact_storage_filename(&original_filename, 96);
    let storage_key = format!("{}_{}", Uuid::new_v4(), compact_filename);
    let file_size = data.len() as i64;
    let content_sha256 = crate::routes::lead_portal_intake::content_sha256(data);

    if let Err(e) = tokio::fs::create_dir_all(FsPath::new(UPLOAD_DIR)).await {
        tracing::error!(error = %e, "create document upload directory");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error"));
    }
    let path = match resolve_safe_upload_path(&storage_key) {
        Ok(path) => path,
        Err(e) => {
            tracing::error!(error = %e, "invalid generated document storage key");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error"));
        }
    };
    let write_path = path.clone();
    let raw_bytes = data.to_vec();
    match tokio::task::spawn_blocking(move || -> Result<(), (&'static str, String)> {
        let sealed =
            seal_document_bytes(&raw_bytes).map_err(|error| ("seal document file", error))?;
        write_sealed_document_private(&write_path, &sealed)
            .map_err(|error| ("write document file", error.to_string()))?;
        Ok(())
    })
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err((context, error))) => {
            tracing::error!(error = %error, "{context}");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error"));
        }
        Err(error) => {
            tracing::error!(error = %error, "write document file task");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error"));
        }
    }

    let insert = sqlx::query(
        r#"INSERT INTO documents (
                id, patient_id, lead_id, order_id, appointment_id, auto_name, original_filename,
                art, category, status, visibility, is_medical, mime_type, file_size,
                storage_key, klinik, ursprung, notes, generated_template_id,
                generated_bindings, generated_manual_text,
                document_direction, document_variant, document_language, access_category,
                document_date, source_person, source_institution, addressee_person,
                addressee_institution, financial_status, payment_due_date, payment_date,
                payment_method, version_root_document_id, replaces_document_id,
                version_number, uploaded_by, document_number, order_intake_context,
                medical_specialty, content_sha256, created_at
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                $8, $9, $10, $11, $12, $13, $14,
                $15, $16, $17, $18, $19,
                $20, $21,
                $22, $23, $24, $25,
                $26, $27, $28, $29,
                $30, $31, $32, $33,
                $34, $35, $36, $37, $38, $39, $40,
                $41, $42,
                -- A document generated for an order shows the order's current
                -- terms, so it is never dated before the last change of them
                -- (`client_terms_changed_at`, written by an earlier request's
                -- clock_timestamp()): the signature paths compare the two, and
                -- a clock that steps back between the change and the
                -- generation must not make the fresh document look outdated.
                CASE WHEN $19 IS NOT NULL AND $4 IS NOT NULL
                     THEN GREATEST(now(), (SELECT GREATEST(o.client_terms_changed_at,
                                                           o.prepayment_terms_changed_at,
                                                           o.payer_terms_changed_at)
                                           FROM orders o WHERE o.id = $4))
                     ELSE now() END
           )"#,
    )
    .bind(document_id)
    .bind(input.patient_id)
    .bind(input.lead_id)
    .bind(input.order_id)
    .bind(input.appointment_id)
    .bind(input.auto_name.trim())
    .bind(original_filename.clone())
    .bind(input.art.trim())
    .bind(input.category)
    .bind(input.status)
    .bind(input.visibility)
    .bind(medical.is_medical)
    .bind(input.mime_type)
    .bind(file_size)
    .bind(storage_key.clone())
    .bind(input.klinik)
    .bind(input.ursprung)
    .bind(input.notes)
    .bind(input.generated_template_id)
    .bind(input.generated_bindings)
    .bind(input.generated_manual_text)
    .bind(input.document_direction)
    .bind(input.document_variant)
    .bind(input.document_language)
    .bind(medical.access_category.as_deref())
    .bind(input.document_date)
    .bind(input.source_person)
    .bind(input.source_institution)
    .bind(input.addressee_person)
    .bind(input.addressee_institution)
    .bind(input.financial_status)
    .bind(input.payment_due_date)
    .bind(input.payment_date)
    .bind(input.payment_method)
    .bind(input.version_root_document_id.unwrap_or(document_id))
    .bind(input.replaces_document_id)
    .bind(input.version_number)
    .bind(input.uploaded_by)
    .bind(input.document_number)
    .bind(
        input
            .generated_bindings
            .and_then(|bindings| bindings.get("_order_intake_context")),
    )
    .bind(input.medical_specialty)
    .bind(&content_sha256);
    let inserted = if let Some(tx) = contract_tx.as_mut() {
        insert.execute(&mut **tx).await
    } else {
        insert.execute(&state.db).await
    };
    if let Err(e) = inserted {
        tracing::error!(error = %e, "insert document row");
        let _ = tokio::fs::remove_file(&path).await;
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save document",
        ));
    }
    if let Some(tx) = contract_tx
        && let Err(error) = tx.commit().await
    {
        tracing::error!(error = %error, "commit contract document identity check");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save document",
        ));
    }
    if medical.enforced {
        state
            .audit_sender
            .try_send(medical_classification_audit_event(
                input.uploaded_by,
                document_id,
                input.category,
                input.art.trim(),
                input.is_medical,
                input.access_category,
                "store_document",
            ));
    }

    release_new_version_like_predecessor(state, document_id, input).await;

    if let Some(lead_id) = input.lead_id
        && !input.is_medical
        && let Err(error) = sqlx::query(
            r#"UPDATE leads
               SET compliance_status = 'documents_sent', updated_at = now()
               WHERE id = $1
                 AND compliance_status = 'pending'
                 AND converted_patient_id IS NULL"#,
        )
        .bind(lead_id)
        .execute(&state.db)
        .await
    {
        tracing::warn!(error = %error, lead_id = %lead_id, "advance lead compliance to documents_sent");
    }

    Ok((document_id, file_size, original_filename, storage_key))
}

pub(super) const ONE_PER_ORDER_TEMPLATES: [&str; 3] =
    ["single_order", "order_cost_estimate", "framework_contract"];

pub(super) async fn released_predecessor(
    state: &AppState,
    document_id: Uuid,
    input: &NewStoredDocument<'_>,
) -> Result<Option<(Uuid, bool)>, sqlx::Error> {
    let released = |id: Uuid| async move {
        sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1 FROM documents d
                   JOIN document_shares ds ON ds.document_id = d.id
                   WHERE d.id = $1
                     AND d.visibility = 'patient_visible'
                     AND ds.channel = 'patient_portal'
                     AND ds.revoked_at IS NULL)"#,
        )
        .bind(id)
        .fetch_one(&state.db)
        .await
    };
    if let Some(replaced) = input.replaces_document_id {
        return Ok(released(replaced).await?.then_some((replaced, true)));
    }
    let (Some(template), Some(patient_id)) = (input.generated_template_id, input.patient_id) else {
        return Ok(None);
    };
    if !ONE_PER_ORDER_TEMPLATES.contains(&template) {
        return Ok(None);
    }
    let earlier: Option<Uuid> = sqlx::query_scalar(
        r#"SELECT d.id FROM documents d
           WHERE d.id <> $1
             AND d.generated_template_id = $2
             AND d.patient_id = $3
             AND d.order_id IS NOT DISTINCT FROM $4
             AND d.status <> 'archived'
             AND d.visibility = 'patient_visible'
             AND EXISTS (SELECT 1 FROM document_shares ds
                         WHERE ds.document_id = d.id
                           AND ds.channel = 'patient_portal'
                           AND ds.revoked_at IS NULL)
           ORDER BY d.created_at DESC, d.id DESC
           LIMIT 1"#,
    )
    .bind(document_id)
    .bind(template)
    .bind(patient_id)
    .bind(input.order_id)
    .fetch_optional(&state.db)
    .await?;
    Ok(earlier.map(|id| (id, false)))
}

pub(super) async fn release_new_version_like_predecessor(
    state: &AppState,
    document_id: Uuid,
    input: &NewStoredDocument<'_>,
) {
    let Some(patient_id) = input.patient_id else {
        return;
    };
    let predecessor = match released_predecessor(state, document_id, input).await {
        Ok(Some(value)) => value,
        Ok(None) => return,
        Err(error) => {
            tracing::error!(%error, %document_id, "find the released earlier version");
            return;
        }
    };
    let (earlier, replaces) = predecessor;
    let recipients: Result<Vec<Uuid>, sqlx::Error> = if replaces {
        match move_portal_release_to_version(&state.db, earlier, document_id).await {
            Ok(_) => {
                sqlx::query_scalar(
                    r#"SELECT DISTINCT shared_with_user_id FROM document_shares
                   WHERE document_id = $1 AND channel = 'patient_portal'
                     AND revoked_at IS NULL AND shared_with_user_id IS NOT NULL"#,
                )
                .bind(document_id)
                .fetch_all(&state.db)
                .await
            }
            Err(error) => Err(error),
        }
    } else {
        let today = crate::app_time::today();
        sqlx::query_scalar(
            r#"WITH eligible AS (
                   SELECT DISTINCT ON (ds.shared_with_user_id)
                          ds.shared_with_user_id, ds.shared_by, ds.requires_confirmation
                   FROM document_shares ds
                   JOIN patient_assignments pa
                     ON pa.patient_id = $3
                    AND pa.user_id = ds.shared_with_user_id
                    AND pa.revoked_at IS NULL
                   JOIN patients p ON p.id = pa.patient_id
                   WHERE ds.document_id = $1
                     AND ds.channel = 'patient_portal'
                     AND ds.revoked_at IS NULL
                     AND ds.shared_with_user_id IS NOT NULL
                     AND NOT (pa.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                              AND p.birth_date <= ($4::date - INTERVAL '18 years')::date)
                   ORDER BY ds.shared_with_user_id, ds.shared_at DESC
               ), released AS (
                   UPDATE documents
                   SET visibility = 'patient_visible'
                   WHERE id = $2 AND EXISTS (SELECT 1 FROM eligible)
               )
               INSERT INTO document_shares (
                   document_id, shared_with_user_id, shared_by, channel, requires_confirmation
               )
               SELECT $2, shared_with_user_id, shared_by, 'patient_portal', requires_confirmation
               FROM eligible
               RETURNING shared_with_user_id"#,
        )
        .bind(earlier)
        .bind(document_id)
        .bind(patient_id)
        .bind(today)
        .fetch_all(&state.db)
        .await
    };
    let recipients = match recipients {
        Ok(recipients) => recipients,
        Err(error) => {
            tracing::error!(%error, %document_id, %earlier, "release the new version to the portal");
            return;
        }
    };
    let auto_name = input.auto_name.trim();
    for recipient_id in &recipients {
        if let Ok(notification_id) = sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params, patient_id)
               VALUES ($1, 'document_release', $2, $3, 'document', $4, $5, $6)
               RETURNING id"#,
        )
        .bind(recipient_id)
        .bind(format!("New document released: {auto_name}"))
        .bind("A new document is available in your patient portal.")
        .bind(document_id)
        .bind(json!({ "document_name": auto_name }))
        .bind(patient_id)
        .fetch_one(&state.db)
        .await
        {
            crate::realtime::publish_notification_event(
                state,
                *recipient_id,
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
    if recipients.is_empty() {
        return;
    }
    state.audit_sender.try_send(audit::domain_event(
        "release_document_version_to_patient_portal",
        Some(input.uploaded_by),
        "document",
        Some(document_id),
        json!({
            "patient_id": patient_id,
            "previous_version_id": earlier,
            "replaces_previous": replaces,
            "recipient_count": recipients.len(),
        }),
    ));
}

pub(crate) async fn store_document_blob(
    data: &[u8],
    original_filename: &str,
) -> Result<(i64, String, String), axum::response::Response> {
    let original_filename = if original_filename.trim().is_empty() {
        "document.bin".to_string()
    } else {
        original_filename.trim().to_string()
    };
    let compact_filename = compact_storage_filename(&original_filename, 96);
    let storage_key = format!("{}_{}", Uuid::new_v4(), compact_filename);
    let file_size = data.len() as i64;

    if let Err(error) = tokio::fs::create_dir_all(FsPath::new(UPLOAD_DIR)).await {
        tracing::error!(error = %error, "create document upload directory");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error"));
    }
    let path = match resolve_safe_upload_path(&storage_key) {
        Ok(path) => path,
        Err(error) => {
            tracing::error!(error = %error, "invalid generated document storage key");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error"));
        }
    };
    let raw_bytes = data.to_vec();
    match tokio::task::spawn_blocking(move || -> Result<(), (&'static str, String)> {
        let sealed =
            seal_document_bytes(&raw_bytes).map_err(|error| ("seal document file", error))?;
        write_sealed_document_private(&path, &sealed)
            .map_err(|error| ("write document file", error.to_string()))?;
        Ok(())
    })
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err((context, error))) => {
            tracing::error!(error = %error, "{context}");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error"));
        }
        Err(error) => {
            tracing::error!(error = %error, "write document file task");
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Storage error"));
        }
    }

    Ok((file_size, storage_key, original_filename))
}

pub(crate) async fn remove_document_blob_checked(storage_key: &str) -> std::io::Result<()> {
    let path = resolve_safe_upload_path(storage_key)?;
    match tokio::fs::remove_file(path).await {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub(crate) async fn remove_document_blob(storage_key: &str) {
    let Ok(path) = resolve_safe_upload_path(storage_key) else {
        tracing::warn!("refusing to remove unsafe document storage key");
        return;
    };
    if let Err(error) = tokio::fs::remove_file(&path).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(error = %error, path = %path.display(), "remove orphaned document blob");
    }
}

pub(crate) async fn stage_document_file_delete(
    storage_key: Option<&str>,
) -> Result<Option<StagedDocumentDelete>, axum::response::Response> {
    let Some(storage_key) = storage_key.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    let original_path = match resolve_safe_upload_path(storage_key) {
        Ok(path) => path,
        Err(error) => {
            tracing::error!(error = %error, "unsafe document storage key on staged delete");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to prepare document file deletion",
            ));
        }
    };
    let staged_path = FsPath::new(UPLOAD_DIR).join(format!(
        ".pending-delete-{}-{storage_key}",
        Uuid::new_v4().simple()
    ));

    match tokio::fs::rename(&original_path, &staged_path).await {
        Ok(_) => Ok(Some(StagedDocumentDelete {
            original_path,
            staged_path,
        })),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => {
            tracing::error!(
                error = %error,
                path = %original_path.display(),
                "stage document file delete"
            );
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to prepare document file deletion",
            ))
        }
    }
}

pub(crate) async fn rollback_staged_document_delete(staged: &StagedDocumentDelete) {
    if let Err(error) = tokio::fs::rename(&staged.staged_path, &staged.original_path).await {
        tracing::error!(
            error = %error,
            staged_path = %staged.staged_path.display(),
            original_path = %staged.original_path.display(),
            "rollback staged document delete"
        );
    }
}

pub(crate) async fn finalize_staged_document_delete(staged: &StagedDocumentDelete) {
    if let Err(error) = tokio::fs::remove_file(&staged.staged_path).await {
        tracing::warn!(
            error = %error,
            staged_path = %staged.staged_path.display(),
            "finalize staged document delete"
        );
    }
}
