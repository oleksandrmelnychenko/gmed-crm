use std::path::{Path as FsPath, PathBuf};

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use uuid::Uuid;

pub(crate) const MAX_FILE_SIZE: usize = 25 * 1024 * 1024;
const UPLOAD_DIR: &str = "uploads/documents";
const MAX_STORAGE_EXTENSION_BYTES: usize = 16;

fn err(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

fn normalize_seed_demo_storage_key(storage_key: &str) -> String {
    storage_key
        .trim_start_matches(['/', '\\'])
        .replace('\\', "/")
}

fn pdf_escape_text(value: &str) -> String {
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

fn build_seed_demo_pdf_bytes(title: &str, filename: &str, storage_key: &str) -> Vec<u8> {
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

fn build_seed_demo_text_bytes(title: &str, filename: &str, storage_key: &str) -> Vec<u8> {
    format!(
        "{title}\n\nThis is a generated placeholder for a seeded demo document.\nFile: {filename}\nStorage key: {storage_key}\n"
    )
    .into_bytes()
}

fn build_seed_demo_document_bytes(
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

fn seal_document_bytes(data: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>, String> {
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
    let Some(registry) = gmed_shared::crypto::shared_registry() else {
        return Err("document key registry is not installed".to_string());
    };
    registry
        .seal_blob(data)
        .map(std::borrow::Cow::Owned)
        .map_err(|error| format!("seal document blob: {error}"))
}

fn open_document_bytes(bytes: Vec<u8>) -> Result<Vec<u8>, std::io::Error> {
    if !gmed_shared::crypto::is_sealed_blob_prefix(&bytes)
        && !gmed_shared::crypto::require_encrypted_blobs()
    {
        return Ok(bytes);
    }
    let registry = gmed_shared::crypto::shared_registry()
        .ok_or_else(|| std::io::Error::other("document key registry is not installed"))?;
    registry
        .open_blob(&bytes)
        .map_err(|error| std::io::Error::other(format!("open document blob: {error}")))
}

fn resolve_safe_upload_path(storage_key: &str) -> Result<PathBuf, std::io::Error> {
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

fn write_sealed_document_private(path: &FsPath, bytes: &[u8]) -> std::io::Result<()> {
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

fn sanitize_filename(name: &str) -> String {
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

fn compact_storage_filename(name: &str, max_len: usize) -> String {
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

pub(crate) async fn store_document_blob(
    data: &[u8],
    original_filename: &str,
) -> Result<(i64, String, String), Response> {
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
