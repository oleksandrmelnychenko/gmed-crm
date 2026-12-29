use super::*;
#[cfg(windows)]
use windows::{
    Graphics::Imaging::BitmapDecoder,
    Media::Ocr::OcrEngine,
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
};

pub(super) const IMAGE_OCR_UNAVAILABLE_MESSAGE: &str = "Image OCR is not available in this environment. Enable Windows OCR support or install the tesseract CLI, otherwise manual transcription is required.";
pub(super) const IMAGE_OCR_NO_TEXT_MESSAGE: &str = "OCR did not detect readable text in the image.";
pub(super) const IMAGE_OCR_FAILED_MESSAGE: &str = "Image OCR failed.";
pub(super) const PDF_TEXT_NO_TEXT_MESSAGE: &str =
    "The PDF does not expose extractable text. Manual transcription is required.";
pub(super) const PDF_TEXT_FAILED_MESSAGE: &str = "PDF text extraction failed.";

pub(super) enum DocumentTextExtractionResult {
    Completed {
        method: &'static str,
        extracted_text: String,
    },
    Unsupported {
        method: &'static str,
        message: &'static str,
    },
    Failed {
        method: &'static str,
        message: &'static str,
    },
}

pub(super) fn document_text_extraction_message(
    status: &str,
    method: Option<&str>,
) -> Option<&'static str> {
    match (status, method.unwrap_or_default()) {
        ("unsupported", "ocr_unavailable") => Some(IMAGE_OCR_UNAVAILABLE_MESSAGE),
        ("unsupported", "windows_ocr") => Some(IMAGE_OCR_NO_TEXT_MESSAGE),
        ("unsupported", "tesseract_cli") => Some(IMAGE_OCR_NO_TEXT_MESSAGE),
        ("unsupported", "html_text") => Some("No extractable text found in the HTML document."),
        ("unsupported", "text_utf8") => Some("No extractable text found in the uploaded document."),
        ("unsupported", "pdf_text") => Some(PDF_TEXT_NO_TEXT_MESSAGE),
        ("unsupported", "unsupported_binary") => {
            Some("Text extraction is not supported for this document type.")
        }
        ("failed", "windows_ocr") => Some(IMAGE_OCR_FAILED_MESSAGE),
        ("failed", "tesseract_cli") => Some(IMAGE_OCR_FAILED_MESSAGE),
        ("failed", "pdf_text") => Some(PDF_TEXT_FAILED_MESSAGE),
        ("failed", _) => Some("Document text extraction failed."),
        _ => None,
    }
}

pub(super) fn document_text_extraction_message_key(
    status: &str,
    method: Option<&str>,
) -> Option<&'static str> {
    match (status, method.unwrap_or_default()) {
        ("unsupported", "ocr_unavailable") => Some("ocr_unavailable"),
        ("unsupported", "windows_ocr") | ("unsupported", "tesseract_cli") => Some("ocr_no_text"),
        ("unsupported", "html_text") => Some("html_no_text"),
        ("unsupported", "text_utf8") => Some("text_no_text"),
        ("unsupported", "pdf_text") => Some("pdf_no_text"),
        ("unsupported", "unsupported_binary") => Some("unsupported_binary"),
        ("failed", "windows_ocr") | ("failed", "tesseract_cli") => Some("ocr_failed"),
        ("failed", "pdf_text") => Some("pdf_failed"),
        ("failed", _) => Some("failed"),
        _ => None,
    }
}

pub(super) fn document_file_extension(original_filename: Option<&str>) -> Option<String> {
    original_filename
        .and_then(|value| FsPath::new(value).extension())
        .and_then(|value| value.to_str())
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty())
}

pub(super) fn normalize_extracted_text(value: &str) -> Option<String> {
    let mut normalized = String::with_capacity(value.len());
    let mut previous_blank_line = false;

    for raw_line in value.replace("\r\n", "\n").replace('\r', "\n").lines() {
        let line = raw_line.replace('\0', "").trim().to_string();
        if line.is_empty() {
            if !previous_blank_line && !normalized.is_empty() {
                normalized.push('\n');
            }
            previous_blank_line = true;
            continue;
        }

        if !normalized.is_empty() && !normalized.ends_with('\n') {
            normalized.push('\n');
        }
        normalized.push_str(&line);
        previous_blank_line = false;
    }

    let trimmed = normalized.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

pub(super) fn strip_html_tags(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut in_tag = false;
    let mut previous_was_space = false;

    for ch in value.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                if !previous_was_space && !output.ends_with('\n') {
                    output.push(' ');
                    previous_was_space = true;
                }
            }
            _ if in_tag => {}
            ch if ch.is_whitespace() => {
                if !previous_was_space {
                    output.push(if ch == '\n' { '\n' } else { ' ' });
                    previous_was_space = true;
                }
            }
            _ => {
                output.push(ch);
                previous_was_space = false;
            }
        }
    }

    output
}

#[cfg(windows)]
pub(super) async fn extract_text_from_image_bytes_windows(
    bytes: &[u8],
) -> Result<Option<String>, &'static str> {
    let stream = InMemoryRandomAccessStream::new().map_err(|_| IMAGE_OCR_UNAVAILABLE_MESSAGE)?;
    let writer =
        DataWriter::CreateDataWriter(&stream).map_err(|_| IMAGE_OCR_UNAVAILABLE_MESSAGE)?;
    writer
        .WriteBytes(bytes)
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;
    writer
        .StoreAsync()
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?
        .await
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;
    stream.Seek(0).map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?
        .await
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;
    let software_bitmap = decoder
        .GetSoftwareBitmapAsync()
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?
        .await
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| IMAGE_OCR_UNAVAILABLE_MESSAGE)?;
    let result: windows::Media::Ocr::OcrResult = engine
        .RecognizeAsync(&software_bitmap)
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?
        .await
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;
    let text = result
        .Text()
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?
        .to_string();
    Ok(normalize_extracted_text(&text))
}

#[cfg(windows)]
pub(super) async fn extract_text_from_image_bytes_windows_bounded(
    bytes: &[u8],
) -> Result<Option<String>, &'static str> {
    let timeout = document_ocr_timeout();
    match tokio::time::timeout(timeout, extract_text_from_image_bytes_windows(bytes)).await {
        Ok(result) => result,
        Err(_) => {
            tracing::warn!(
                timeout_secs = timeout.as_secs(),
                "Windows OCR timed out; trying local Tesseract"
            );
            Err(IMAGE_OCR_FAILED_MESSAGE)
        }
    }
}

pub(super) const DEFAULT_DOCUMENT_OCR_TIMEOUT_SECONDS: u64 = 30;
pub(super) const MAX_DOCUMENT_OCR_TIMEOUT_SECONDS: u64 = 120;
pub(super) const DEFAULT_DOCUMENT_OCR_MAX_CONCURRENCY: usize = 2;
pub(super) const MAX_DOCUMENT_OCR_MAX_CONCURRENCY: usize = 8;
pub(super) const DEFAULT_DOCUMENT_OCR_LANGUAGES: &str = "deu+eng+ukr+rus";
pub(super) static DOCUMENT_OCR_SEMAPHORE: OnceLock<tokio::sync::Semaphore> = OnceLock::new();

pub(super) fn parse_document_ocr_timeout_seconds(value: Option<&str>) -> u64 {
    value
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|seconds| (1..=MAX_DOCUMENT_OCR_TIMEOUT_SECONDS).contains(seconds))
        .unwrap_or(DEFAULT_DOCUMENT_OCR_TIMEOUT_SECONDS)
}

pub(super) fn document_ocr_timeout() -> std::time::Duration {
    let configured = std::env::var("DOCUMENT_OCR_TIMEOUT_SECONDS").ok();
    std::time::Duration::from_secs(parse_document_ocr_timeout_seconds(configured.as_deref()))
}

pub(super) fn parse_document_ocr_max_concurrency(value: Option<&str>) -> usize {
    value
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|value| (1..=MAX_DOCUMENT_OCR_MAX_CONCURRENCY).contains(value))
        .unwrap_or(DEFAULT_DOCUMENT_OCR_MAX_CONCURRENCY)
}

pub(crate) fn document_ocr_semaphore() -> &'static tokio::sync::Semaphore {
    DOCUMENT_OCR_SEMAPHORE.get_or_init(|| {
        let configured = std::env::var("DOCUMENT_OCR_MAX_CONCURRENCY").ok();
        tokio::sync::Semaphore::new(parse_document_ocr_max_concurrency(configured.as_deref()))
    })
}

pub(super) fn valid_tesseract_language_spec(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.split('+').all(|language| {
            !language.is_empty()
                && language
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        })
}

pub(super) fn document_ocr_languages() -> String {
    std::env::var("DOCUMENT_OCR_LANGUAGES")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| valid_tesseract_language_spec(value))
        .unwrap_or_else(|| DEFAULT_DOCUMENT_OCR_LANGUAGES.to_string())
}

pub(super) fn tesseract_input_extension(original_filename: Option<&str>) -> &'static str {
    match document_file_extension(original_filename).as_deref() {
        Some("jpg" | "jpeg") => "jpg",
        Some("bmp") => "bmp",
        Some("tif" | "tiff") => "tiff",
        Some("gif") => "gif",
        Some("webp") => "webp",
        _ => "png",
    }
}

pub(crate) fn create_private_ocr_temp_file(path: &FsPath) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map(drop)
}

pub(super) struct TempFileGuard(Option<std::path::PathBuf>);

impl TempFileGuard {
    pub(super) fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub(super) struct TempDirGuard(Option<std::path::PathBuf>);

impl TempDirGuard {
    pub(super) fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

pub(super) async fn run_tesseract_ocr_in_temp_file(
    temp_path: &FsPath,
    bytes: &[u8],
    languages: &str,
    timeout: std::time::Duration,
    deadline: tokio::time::Instant,
    queue_wait_ms: u64,
) -> Result<Option<String>, &'static str> {
    let temp_path_for_create = temp_path.to_path_buf();
    tokio::task::spawn_blocking(move || create_private_ocr_temp_file(&temp_path_for_create))
        .await
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;

    tokio::fs::write(temp_path, bytes)
        .await
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;

    let executables: &[&str] = if cfg!(windows) {
        &["tesseract.exe", "tesseract"]
    } else {
        &["tesseract"]
    };

    for executable in executables {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            tracing::warn!(
                timeout_secs = timeout.as_secs(),
                queue_wait_ms,
                "tesseract OCR deadline exhausted before process start"
            );
            return Err(IMAGE_OCR_FAILED_MESSAGE);
        }
        let mut command = crate::subprocess::sanitized_tokio_command(executable);
        command
            .env("OMP_THREAD_LIMIT", "1")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .arg(temp_path)
            .arg("stdout")
            .arg("--oem")
            .arg("1")
            .arg("--psm")
            .arg("3")
            .arg("-l")
            .arg(languages)
            .arg("-c")
            .arg("preserve_interword_spaces=1")
            .kill_on_drop(true);

        match tokio::time::timeout(remaining, command.output()).await {
            Ok(Ok(output)) => {
                if output.status.success() {
                    let text = String::from_utf8_lossy(&output.stdout);
                    return Ok(normalize_extracted_text(&text));
                }

                return Err(IMAGE_OCR_FAILED_MESSAGE);
            }
            Ok(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Ok(Err(error)) => {
                tracing::warn!(error = %error, executable, "tesseract OCR process failed");
                return Err(IMAGE_OCR_FAILED_MESSAGE);
            }
            Err(_) => {
                tracing::warn!(
                    timeout_secs = timeout.as_secs(),
                    queue_wait_ms,
                    executable,
                    "tesseract OCR timed out"
                );
                return Err(IMAGE_OCR_FAILED_MESSAGE);
            }
        }
    }

    Err(IMAGE_OCR_UNAVAILABLE_MESSAGE)
}

pub(super) async fn extract_text_from_image_bytes_tesseract(
    bytes: &[u8],
    original_filename: Option<&str>,
) -> Result<Option<String>, &'static str> {
    let timeout = document_ocr_timeout();
    let deadline = tokio::time::Instant::now() + timeout;
    let queue_started = std::time::Instant::now();
    let _permit = match tokio::time::timeout(timeout, document_ocr_semaphore().acquire()).await {
        Ok(Ok(permit)) => permit,
        Ok(Err(_)) => return Err(IMAGE_OCR_UNAVAILABLE_MESSAGE),
        Err(_) => {
            tracing::warn!(
                timeout_secs = timeout.as_secs(),
                "tesseract OCR concurrency queue timed out"
            );
            return Err(IMAGE_OCR_FAILED_MESSAGE);
        }
    };
    let queue_wait_ms = u64::try_from(queue_started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let extension = tesseract_input_extension(original_filename);
    let mut temp_path = std::env::temp_dir();
    temp_path.push(format!("gmed-doc-ocr-{}.{}", Uuid::new_v4(), extension));
    let languages = document_ocr_languages();
    let mut temp_guard = TempFileGuard(Some(temp_path.clone()));
    let result = run_tesseract_ocr_in_temp_file(
        &temp_path,
        bytes,
        &languages,
        timeout,
        deadline,
        queue_wait_ms,
    )
    .await;
    temp_guard.disarm();
    let _ = tokio::fs::remove_file(&temp_path).await;
    result
}

pub(super) const MAX_SCANNED_PDF_OCR_PAGES: u32 = 15;
pub(super) const MAX_SCANNED_PDF_OCR_DURATION: std::time::Duration =
    std::time::Duration::from_secs(90);

pub(super) async fn run_scanned_pdf_ocr_in_work_dir(
    work_dir: &FsPath,
    bytes: &[u8],
) -> Result<Option<String>, &'static str> {
    let pdf_path = work_dir.join("source.pdf");
    let work_dir_for_create = work_dir.to_path_buf();
    let pdf_path_for_create = pdf_path.clone();
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&work_dir_for_create)?;
        create_private_ocr_temp_file(&pdf_path_for_create)?;
        Ok(())
    })
    .await
    .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?
    .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;
    tokio::fs::write(&pdf_path, bytes)
        .await
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;

    let timeout = document_ocr_timeout();
    let doc_budget = timeout
        .saturating_mul(3)
        .min(MAX_SCANNED_PDF_OCR_DURATION)
        .max(timeout);
    let doc_deadline = tokio::time::Instant::now() + doc_budget;

    {
        let remaining = doc_deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(IMAGE_OCR_FAILED_MESSAGE);
        }
        let step_budget = remaining.min(timeout);
        let _permit =
            match tokio::time::timeout(step_budget, document_ocr_semaphore().acquire()).await {
                Ok(Ok(permit)) => permit,
                Ok(Err(_)) => return Err(IMAGE_OCR_UNAVAILABLE_MESSAGE),
                Err(_) => {
                    tracing::warn!(
                        timeout_secs = step_budget.as_secs(),
                        "pdftoppm OCR concurrency queue timed out"
                    );
                    return Err(IMAGE_OCR_FAILED_MESSAGE);
                }
            };
        let remaining_after_wait = doc_deadline
            .saturating_duration_since(tokio::time::Instant::now())
            .min(timeout);
        if remaining_after_wait.is_zero() {
            return Err(IMAGE_OCR_FAILED_MESSAGE);
        }
        let mut command = crate::subprocess::sanitized_tokio_command("pdftoppm");
        command
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .arg("-r")
            .arg("300")
            .arg("-scale-to")
            .arg("3508")
            .arg("-gray")
            .arg("-png")
            .arg("-f")
            .arg("1")
            .arg("-l")
            .arg(MAX_SCANNED_PDF_OCR_PAGES.to_string())
            .arg(&pdf_path)
            .arg(work_dir.join("page"))
            .kill_on_drop(true);
        match tokio::time::timeout(remaining_after_wait, command.output()).await {
            Ok(Ok(output)) if output.status.success() => {}
            Ok(Ok(_)) => return Err(IMAGE_OCR_FAILED_MESSAGE),
            Ok(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(IMAGE_OCR_UNAVAILABLE_MESSAGE);
            }
            Ok(Err(error)) => {
                tracing::warn!(error = %error, "pdftoppm process failed");
                return Err(IMAGE_OCR_FAILED_MESSAGE);
            }
            Err(_) => {
                tracing::warn!(
                    timeout_secs = remaining_after_wait.as_secs(),
                    "pdftoppm timed out"
                );
                return Err(IMAGE_OCR_FAILED_MESSAGE);
            }
        }
    }

    let mut pages = Vec::new();
    let mut entries = tokio::fs::read_dir(work_dir)
        .await
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("page") && name.ends_with(".png") {
            pages.push(entry.path());
        }
    }
    pages.sort();

    let mut page_texts = Vec::new();
    for page in pages {
        let remaining = doc_deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            tracing::warn!(
                extracted_pages = page_texts.len(),
                "scanned PDF OCR hit shared document deadline"
            );
            break;
        }
        let image = tokio::fs::read(&page)
            .await
            .map_err(|_| IMAGE_OCR_FAILED_MESSAGE)?;
        match tokio::time::timeout(
            remaining,
            extract_text_from_image_bytes_tesseract(&image, Some("page.png")),
        )
        .await
        {
            Ok(Ok(Some(text))) => page_texts.push(text),
            Ok(Ok(None)) => {}
            Ok(Err(err)) => return Err(err),
            Err(_) => {
                tracing::warn!(
                    extracted_pages = page_texts.len(),
                    "scanned PDF OCR page hit shared document deadline"
                );
                break;
            }
        }
    }
    Ok(normalize_extracted_text(&page_texts.join("\n\n")))
}

pub(super) async fn extract_text_from_scanned_pdf_bytes(
    bytes: &[u8],
) -> Result<Option<String>, &'static str> {
    let mut work_dir = std::env::temp_dir();
    work_dir.push(format!("gmed-pdf-ocr-{}", Uuid::new_v4()));
    let mut work_dir_guard = TempDirGuard(Some(work_dir.clone()));
    let result = run_scanned_pdf_ocr_in_work_dir(&work_dir, bytes).await;
    work_dir_guard.disarm();
    let _ = tokio::fs::remove_dir_all(&work_dir).await;
    result
}

pub(super) async fn extract_text_from_image_bytes(
    bytes: &[u8],
    original_filename: Option<&str>,
) -> (&'static str, Result<Option<String>, &'static str>) {
    #[cfg(windows)]
    {
        match extract_text_from_image_bytes_windows_bounded(bytes).await {
            Ok(Some(extracted_text)) => ("windows_ocr", Ok(Some(extracted_text))),
            Ok(None) => {
                match extract_text_from_image_bytes_tesseract(bytes, original_filename).await {
                    Ok(Some(extracted_text)) => ("tesseract_cli", Ok(Some(extracted_text))),
                    Ok(None) => ("windows_ocr", Ok(None)),
                    Err(_) => ("windows_ocr", Ok(None)),
                }
            }
            Err(message) if message == IMAGE_OCR_UNAVAILABLE_MESSAGE => {
                match extract_text_from_image_bytes_tesseract(bytes, original_filename).await {
                    Ok(result) => ("tesseract_cli", Ok(result)),
                    Err(fallback_message) if fallback_message == IMAGE_OCR_UNAVAILABLE_MESSAGE => {
                        ("ocr_unavailable", Err(IMAGE_OCR_UNAVAILABLE_MESSAGE))
                    }
                    Err(fallback_message) => ("tesseract_cli", Err(fallback_message)),
                }
            }
            Err(message) => {
                match extract_text_from_image_bytes_tesseract(bytes, original_filename).await {
                    Ok(result) => ("tesseract_cli", Ok(result)),
                    Err(_) => ("windows_ocr", Err(message)),
                }
            }
        }
    }

    #[cfg(not(windows))]
    {
        match extract_text_from_image_bytes_tesseract(bytes, original_filename).await {
            Ok(result) => ("tesseract_cli", Ok(result)),
            Err(message) if message == IMAGE_OCR_UNAVAILABLE_MESSAGE => {
                ("ocr_unavailable", Err(IMAGE_OCR_UNAVAILABLE_MESSAGE))
            }
            Err(message) => ("tesseract_cli", Err(message)),
        }
    }
}

pub(super) async fn extract_document_text_from_bytes(
    mime_type: Option<&str>,
    original_filename: Option<&str>,
    bytes: &[u8],
) -> DocumentTextExtractionResult {
    let mime = mime_type.unwrap_or_default().trim().to_lowercase();
    let extension = document_file_extension(original_filename);

    let is_html = mime.contains("html") || matches!(extension.as_deref(), Some("html" | "htm"));
    let is_pdf = mime == "application/pdf" || matches!(extension.as_deref(), Some("pdf"));
    let is_image = mime.starts_with("image/")
        || matches!(
            extension.as_deref(),
            Some("png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "gif" | "webp")
        );
    let is_text_like = mime.starts_with("text/")
        || matches!(
            extension.as_deref(),
            Some("txt" | "md" | "csv" | "tsv" | "json" | "xml" | "yaml" | "yml" | "log")
        );

    if is_html {
        let text = strip_html_tags(&String::from_utf8_lossy(bytes));
        return match normalize_extracted_text(&text) {
            Some(extracted_text) => DocumentTextExtractionResult::Completed {
                method: "html_text",
                extracted_text,
            },
            None => DocumentTextExtractionResult::Unsupported {
                method: "html_text",
                message: "No extractable text found in the HTML document.",
            },
        };
    }

    if is_text_like {
        return match normalize_extracted_text(&String::from_utf8_lossy(bytes)) {
            Some(extracted_text) => DocumentTextExtractionResult::Completed {
                method: "text_utf8",
                extracted_text,
            },
            None => DocumentTextExtractionResult::Unsupported {
                method: "text_utf8",
                message: "No extractable text found in the uploaded document.",
            },
        };
    }

    if is_pdf {
        let pdf_bytes = bytes.to_vec();
        let extraction = match tokio::time::timeout(
            std::time::Duration::from_secs(15),
            tokio::task::spawn_blocking(move || {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    pdf_extract::extract_text_from_mem(&pdf_bytes)
                }))
            }),
        )
        .await
        {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => {
                tracing::warn!("pdf text extraction worker task failed");
                return DocumentTextExtractionResult::Failed {
                    method: "pdf_text",
                    message: PDF_TEXT_FAILED_MESSAGE,
                };
            }
            Err(_) => {
                tracing::warn!("pdf text extraction timed out");
                return DocumentTextExtractionResult::Failed {
                    method: "pdf_text",
                    message: PDF_TEXT_FAILED_MESSAGE,
                };
            }
        };
        return match extraction {
            Ok(Ok(text)) => match normalize_extracted_text(&text) {
                Some(extracted_text) => DocumentTextExtractionResult::Completed {
                    method: "pdf_text",
                    extracted_text,
                },
                None => match extract_text_from_scanned_pdf_bytes(bytes).await {
                    Ok(Some(extracted_text)) => DocumentTextExtractionResult::Completed {
                        method: "tesseract_cli",
                        extracted_text,
                    },
                    Ok(None) => DocumentTextExtractionResult::Unsupported {
                        method: "pdf_text",
                        message: PDF_TEXT_NO_TEXT_MESSAGE,
                    },
                    Err(message) => {
                        if message != IMAGE_OCR_UNAVAILABLE_MESSAGE {
                            tracing::warn!("scanned PDF OCR failed");
                        }
                        DocumentTextExtractionResult::Unsupported {
                            method: "pdf_text",
                            message: PDF_TEXT_NO_TEXT_MESSAGE,
                        }
                    }
                },
            },
            Ok(Err(_)) => DocumentTextExtractionResult::Failed {
                method: "pdf_text",
                message: PDF_TEXT_FAILED_MESSAGE,
            },
            Err(_) => {
                tracing::warn!("pdf text extraction panicked");
                DocumentTextExtractionResult::Failed {
                    method: "pdf_text",
                    message: PDF_TEXT_FAILED_MESSAGE,
                }
            }
        };
    }

    if is_image {
        let (method, extraction_result) =
            extract_text_from_image_bytes(bytes, original_filename).await;

        return match extraction_result {
            Ok(Some(extracted_text)) => DocumentTextExtractionResult::Completed {
                method,
                extracted_text,
            },
            Ok(None) => DocumentTextExtractionResult::Unsupported {
                method,
                message: IMAGE_OCR_NO_TEXT_MESSAGE,
            },
            Err(message) if method == "ocr_unavailable" => {
                DocumentTextExtractionResult::Unsupported { method, message }
            }
            Err(message) => DocumentTextExtractionResult::Failed { method, message },
        };
    }

    DocumentTextExtractionResult::Unsupported {
        method: "unsupported_binary",
        message: "Text extraction is not supported for this document type.",
    }
}

pub(super) async fn store_document_text_extraction_result(
    state: &AppState,
    document_id: Uuid,
    actor_id: Uuid,
    result: &DocumentTextExtractionResult,
) -> Result<(), axum::response::Response> {
    let (status, method, extracted_text) = match result {
        DocumentTextExtractionResult::Completed {
            method,
            extracted_text,
        } => ("completed", *method, Some(extracted_text.as_str())),
        DocumentTextExtractionResult::Unsupported { method, .. } => ("unsupported", *method, None),
        DocumentTextExtractionResult::Failed { method, .. } => ("failed", *method, None),
    };

    sqlx::query(
        r#"UPDATE documents
           SET extracted_text = $2,
               text_extraction_status = $3,
               text_extraction_method = $4,
               text_extracted_at = now(),
               text_extracted_by = $5
           WHERE id = $1
             -- A file deleted while the extraction ran gets no text back
             -- (security review F-068).
             AND file_deleted_at IS NULL
             AND storage_key IS NOT NULL"#,
    )
    .bind(document_id)
    .bind(extracted_text)
    .bind(status)
    .bind(method)
    .bind(actor_id)
    .execute(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, document_id = %document_id, "store document text extraction");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to store document text extraction",
        )
    })?;

    if let DocumentTextExtractionResult::Completed { extracted_text, .. } = result {
        let _ = sqlx::query(
            r#"UPDATE document_translation_requests
               SET source_text = $2
               WHERE document_id = $1
                 AND status IN ('pending', 'in_progress')
                 AND COALESCE(trim(source_text), '') = ''
                 AND EXISTS (
                     SELECT 1 FROM documents d
                     WHERE d.id = $1 AND d.file_deleted_at IS NULL
                       AND d.storage_key IS NOT NULL
                 )"#,
        )
        .bind(document_id)
        .bind(extracted_text)
        .execute(&state.db)
        .await;
    }

    Ok(())
}

pub(super) async fn extract_document_text_and_store(
    state: &AppState,
    document_id: Uuid,
    original_filename: Option<&str>,
    mime_type: Option<&str>,
    storage_key: &str,
    actor_id: Uuid,
) -> Result<DocumentTextExtractionResult, axum::response::Response> {
    let bytes = read_document_storage_bytes(
        document_id,
        storage_key,
        mime_type,
        original_filename,
        original_filename,
    )
    .await
    .map_err(|_| {
        tracing::error!("read document file for text extraction failed");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to read document file for text extraction",
        )
    })?;

    let result = extract_document_text_from_bytes(mime_type, original_filename, &bytes).await;
    store_document_text_extraction_result(state, document_id, actor_id, &result).await?;
    Ok(result)
}

pub(super) async fn best_effort_extract_document_text_and_store(
    state: &AppState,
    document_id: Uuid,
    original_filename: Option<&str>,
    mime_type: Option<&str>,
    storage_key: &str,
    actor_id: Uuid,
) {
    if let Err(resp) = extract_document_text_and_store(
        state,
        document_id,
        original_filename,
        mime_type,
        storage_key,
        actor_id,
    )
    .await
    {
        tracing::warn!(
            document_id = %document_id,
            status = %resp.status(),
            "best-effort document text extraction failed"
        );
    }
}

/// Papers whose own dates (birth, issue, expiry, signature) must not be taken for a document date.
pub(super) fn document_date_is_readable(
    art: &str,
    category: Option<&str>,
    mime_type: &str,
) -> bool {
    let code = |value: &str| value.trim().to_lowercase();
    let art = code(art);
    let category = category.map(code).unwrap_or_default();
    let mime_type = code(mime_type);
    let personal_paper = is_identity_document_classification(&art, Some(&category))
        || is_other_person_document(&art)
        || is_aml_paper_parts(Some(&category), Some(&art), None)
        || super::acl::CONSENT_DOCUMENT_CODES.contains(&art.as_str())
        || category == "consent";
    !personal_paper
        && (mime_type.starts_with("application/pdf")
            || mime_type.starts_with("image/")
            || mime_type.starts_with("text/plain"))
}

/// The file is still being read for its date. A reader that never answers must not keep the
/// form waiting, so an old job no longer counts.
pub(super) async fn document_date_reading(
    state: &AppState,
    document_id: Uuid,
) -> Result<bool, axum::response::Response> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM document_auto_naming_jobs job
               JOIN documents d ON d.id = job.document_id
               WHERE job.document_id = $1
                 AND d.document_date IS NULL
                 AND job.status IN ('queued', 'processing')
                 AND job.created_at > now() - interval '15 minutes'
           )"#,
    )
    .bind(document_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %document_id, "load document date reading");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load document")
    })
}

pub(super) async fn enqueue_document_auto_naming(
    state: &AppState,
    document_id: Uuid,
    provisional_auto_name: &str,
    requested_by: Uuid,
    rename: bool,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"INSERT INTO document_auto_naming_jobs (
                document_id, provisional_auto_name, requested_by, rename
           ) VALUES ($1, $2, $3, $4)
           ON CONFLICT (document_id) DO UPDATE
           SET provisional_auto_name = EXCLUDED.provisional_auto_name,
               requested_by = EXCLUDED.requested_by,
               rename = EXCLUDED.rename,
               status = 'queued', result = '{}'::jsonb, error_code = NULL,
               worker_id = NULL, locked_at = NULL, completed_at = NULL,
               updated_at = now()"#,
    )
    .bind(document_id)
    .bind(provisional_auto_name.trim())
    .bind(requested_by)
    .bind(rename)
    .execute(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, document_id = %document_id, "queue document auto naming");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to queue document recognition",
        )
    })?;
    Ok(())
}

pub(super) async fn get_document_text_extraction(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsView) {
        return resp;
    }

    let (assignment_set, row) = match tokio::try_join!(
        load_assignment_set(&state, &auth),
        fetch_document_row(&state, id, auth.user_id),
    ) {
        Ok((assignment_set, Some(row))) => (assignment_set, row),
        Ok((_, None)) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };

    let baseline_view = can_view_document_row(&auth, &row, &assignment_set);
    let allowed = match document_row_capability_allowed(
        &state,
        &auth,
        &row,
        AccessCapability::View,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    if !allowed {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    Json(document_text_extraction_json(&row)).into_response()
}

pub(super) async fn run_document_text_extraction(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ]) {
        return resp;
    }

    let (assignment_set, row) = match tokio::try_join!(
        load_assignment_set(&state, &auth),
        fetch_document_row(&state, id, auth.user_id),
    ) {
        Ok((assignment_set, Some(row))) => (assignment_set, row),
        Ok((_, None)) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };

    let baseline_view = can_view_document_row(&auth, &row, &assignment_set);
    let can_view = match document_row_capability_allowed(
        &state,
        &auth,
        &row,
        AccessCapability::View,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    let can_use = match document_row_capability_allowed(
        &state,
        &auth,
        &row,
        AccessCapability::Use,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    if !can_view || !can_use {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
        && let Err(resp) = crate::routes::patients::ensure_patient_processing_allows(
            &state,
            patient_id,
            "extracting text from the document",
        )
        .await
    {
        return resp;
    }

    let Some(storage_key) = row
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default()
    else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Document file is not available for text extraction",
        );
    };

    let result = match extract_document_text_and_store(
        &state,
        id,
        row.try_get::<Option<String>, _>("original_filename")
            .unwrap_or_default()
            .as_deref(),
        row.try_get::<Option<String>, _>("mime_type")
            .unwrap_or_default()
            .as_deref(),
        storage_key.as_str(),
        auth.user_id,
    )
    .await
    {
        Ok(result) => result,
        Err(resp) => return resp,
    };

    state.audit_sender.try_send(audit::domain_event(
        "run_document_text_extraction",
        Some(auth.user_id),
        "document",
        Some(id),
        json!({
            "result": match result {
                DocumentTextExtractionResult::Completed { method, .. } => json!({ "status": "completed", "method": method }),
                DocumentTextExtractionResult::Unsupported { method, message } => json!({ "status": "unsupported", "method": method, "message": message }),
                DocumentTextExtractionResult::Failed { method, message } => json!({ "status": "failed", "method": method, "message": message }),
            }
        }),
    ));

    let fresh_row = match fetch_document_row(&state, id, auth.user_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };

    Json(document_text_extraction_json(&fresh_row)).into_response()
}
