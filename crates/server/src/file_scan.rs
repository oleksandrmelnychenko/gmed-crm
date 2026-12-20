pub use gmed_doc_engine::file_scan::{FileScanOutcome, MALWARE_FOUND};

pub fn ensure_upload_scanner_ready() -> Result<(), String> {
    gmed_doc_engine::file_scan::ensure_upload_scanner_ready(
        crate::config::is_production_env_from_process(),
    )
}

pub async fn scan_upload_bytes(
    original_filename: Option<&str>,
    bytes: &[u8],
) -> Result<FileScanOutcome, String> {
    gmed_doc_engine::file_scan::scan_upload_bytes(
        original_filename,
        bytes,
        crate::config::is_production_env_from_process(),
    )
    .await
}

pub async fn scan_upload_batch(files: Vec<Vec<u8>>) -> Result<FileScanOutcome, String> {
    gmed_doc_engine::file_scan::scan_upload_batch(
        files,
        crate::config::is_production_env_from_process(),
    )
    .await
}
