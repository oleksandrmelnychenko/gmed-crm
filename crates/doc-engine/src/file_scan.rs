use std::{
    fs::OpenOptions,
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use tokio::sync::Semaphore;
use uuid::Uuid;

pub const MALWARE_FOUND: &str = "File failed malware scan";

const MAX_CONCURRENT_CLI_SCANS: usize = 2;
const MAX_CONCURRENT_CLAMD_SCANS: usize = 4;
const CLAMD_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const CLAMD_IO_TIMEOUT: Duration = Duration::from_secs(30);
const CLAMD_CHUNK_BYTES: usize = 64 * 1024;
const MAX_CLAMD_RESPONSE_BYTES: usize = 1024;

static SCAN_SEMAPHORE: OnceLock<Arc<Semaphore>> = OnceLock::new();

fn scan_semaphore() -> &'static Arc<Semaphore> {
    SCAN_SEMAPHORE.get_or_init(|| {
        let permits = if clamd_addr().is_some() {
            MAX_CONCURRENT_CLAMD_SCANS
        } else {
            MAX_CONCURRENT_CLI_SCANS
        };
        Arc::new(Semaphore::new(permits))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileScanOutcome {
    Clean,
    Skipped,
}

struct TempScanFileGuard(PathBuf);

impl Drop for TempScanFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).ok().is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

fn clamd_addr() -> Option<String> {
    std::env::var("GMED_CLAMD_ADDR")
        .or_else(|_| std::env::var("CLAMD_HOST"))
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(|value| {
            if value.contains(':') {
                value
            } else {
                format!("{value}:3310")
            }
        })
}

fn scanner_required(is_production: bool) -> bool {
    env_flag("GMED_UPLOAD_SCANNER_REQUIRED") || is_production
}

fn scanner_disabled() -> bool {
    env_flag("GMED_UPLOAD_SCANNER_DISABLED")
}

fn write_private_scan_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to prepare virus scan directory: {error}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }

    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|error| format!("Failed to stage upload for virus scan: {error}"))?;
    file.write_all(bytes)
        .map_err(|error| format!("Failed to stage upload for virus scan: {error}"))?;
    Ok(())
}

fn scan_bytes_via_clamd_sync(addr: &str, bytes: &[u8]) -> Result<FileScanOutcome, String> {
    let socket_addr = addr
        .to_socket_addrs()
        .map_err(|error| format!("Failed to resolve clamd address: {error}"))?
        .next()
        .ok_or_else(|| "clamd address resolved to no socket address".to_string())?;
    let mut stream = TcpStream::connect_timeout(&socket_addr, CLAMD_CONNECT_TIMEOUT)
        .map_err(|error| format!("Failed to connect to clamd: {error}"))?;
    let _ = stream.set_read_timeout(Some(CLAMD_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CLAMD_IO_TIMEOUT));

    stream
        .write_all(b"zINSTREAM\0")
        .map_err(|error| format!("Failed to start clamd INSTREAM: {error}"))?;
    for chunk in bytes.chunks(CLAMD_CHUNK_BYTES) {
        let len = u32::try_from(chunk.len())
            .map_err(|_| "Chunk length exceeds clamd protocol limit".to_string())?;
        stream
            .write_all(&len.to_be_bytes())
            .and_then(|()| stream.write_all(chunk))
            .map_err(|error| format!("Failed to stream bytes to clamd: {error}"))?;
    }
    stream
        .write_all(&0u32.to_be_bytes())
        .map_err(|error| format!("Failed to terminate clamd INSTREAM: {error}"))?;
    let _ = stream.flush();

    let mut response = Vec::new();
    let mut limited = stream.take(MAX_CLAMD_RESPONSE_BYTES as u64);
    limited
        .read_to_end(&mut response)
        .map_err(|error| format!("Failed to read clamd response: {error}"))?;
    let text = String::from_utf8_lossy(&response)
        .trim_end_matches(['\0', '\r', '\n', ' '])
        .to_string();
    if text.ends_with("OK") {
        Ok(FileScanOutcome::Clean)
    } else if text.ends_with("FOUND") {
        Err(MALWARE_FOUND.to_string())
    } else {
        Err("clamd failed to scan upload".to_string())
    }
}

pub fn ensure_upload_scanner_ready(is_production: bool) -> Result<(), String> {
    let required = scanner_required(is_production);
    if required && scanner_disabled() {
        return Err(
            "GMED_UPLOAD_SCANNER_DISABLED cannot be combined with GMED_UPLOAD_SCANNER_REQUIRED"
                .to_string(),
        );
    }
    if !required {
        return Ok(());
    }
    let probe_bytes = b"GMED malware scanner readiness probe";
    if let Some(addr) = clamd_addr() {
        return match scan_bytes_via_clamd_sync(&addr, probe_bytes) {
            Ok(FileScanOutcome::Clean) => Ok(()),
            Ok(FileScanOutcome::Skipped) => {
                Err("Malware scanner readiness probe was skipped".into())
            }
            Err(error) => Err(format!("Malware scanner readiness probe failed: {error}")),
        };
    }
    let probe_path = std::env::temp_dir()
        .join("gmed-upload-scan")
        .join(format!("{}_readiness.txt", Uuid::new_v4()));
    let _guard = TempScanFileGuard(probe_path.clone());
    write_private_scan_file(&probe_path, probe_bytes)
        .map_err(|error| format!("Failed to write scanner readiness probe: {error}"))?;
    match run_scan_command(&probe_path, is_production) {
        Ok(FileScanOutcome::Clean) => Ok(()),
        Ok(FileScanOutcome::Skipped) => Err("Malware scanner readiness probe was skipped".into()),
        Err(error) => Err(format!("Malware scanner readiness probe failed: {error}")),
    }
}

pub async fn scan_upload_bytes(
    original_filename: Option<&str>,
    bytes: &[u8],
    is_production: bool,
) -> Result<FileScanOutcome, String> {
    if scanner_disabled() && !scanner_required(is_production) {
        return Ok(FileScanOutcome::Skipped);
    }
    let _permit = scan_semaphore()
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| "Virus scanner concurrency limiter closed".to_string())?;

    if let Some(addr) = clamd_addr() {
        let payload = bytes.to_vec();
        return tokio::task::spawn_blocking(move || scan_bytes_via_clamd_sync(&addr, &payload))
            .await
            .map_err(|e| format!("Virus scan task failed: {e}"))?;
    }

    let temp_path = build_temp_scan_path(original_filename);
    let payload = bytes.to_vec();
    tokio::task::spawn_blocking(move || {
        let _guard = TempScanFileGuard(temp_path.clone());
        write_private_scan_file(&temp_path, &payload)?;
        run_scan_command(&temp_path, is_production)
    })
    .await
    .map_err(|e| format!("Virus scan task failed: {e}"))?
}

struct TempScanDirGuard(PathBuf);

impl Drop for TempScanDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Scans several uploads that arrived in one request as one job. A medical imaging
/// study is hundreds of small files; without a scanner daemon every scan starts the
/// command-line scanner, which loads its whole signature database each time, so the
/// files of one request are staged together and checked by a single run.
pub async fn scan_upload_batch(
    files: Vec<Vec<u8>>,
    is_production: bool,
) -> Result<FileScanOutcome, String> {
    if scanner_disabled() && !scanner_required(is_production) {
        return Ok(FileScanOutcome::Skipped);
    }
    if files.is_empty() {
        return Ok(FileScanOutcome::Clean);
    }
    let _permit = scan_semaphore()
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| "Virus scanner concurrency limiter closed".to_string())?;

    let addr = clamd_addr();
    tokio::task::spawn_blocking(move || {
        if let Some(addr) = addr {
            for bytes in &files {
                scan_bytes_via_clamd_sync(&addr, bytes)?;
            }
            return Ok(FileScanOutcome::Clean);
        }
        let dir = std::env::temp_dir()
            .join("gmed-upload-scan")
            .join(format!("batch-{}", Uuid::new_v4()));
        let _guard = TempScanDirGuard(dir.clone());
        for (index, bytes) in files.iter().enumerate() {
            write_private_scan_file(&dir.join(format!("{index}.bin")), bytes)?;
        }
        run_scan_command(&dir, is_production)
    })
    .await
    .map_err(|e| format!("Virus scan task failed: {e}"))?
}

fn build_temp_scan_path(original_filename: Option<&str>) -> PathBuf {
    let ext = original_filename
        .and_then(|name| {
            let trimmed = name.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
            trimmed.rsplit_once('.').map(|(_, ext)| ext)
        })
        .map(|ext| {
            ext.chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .take(16)
                .collect::<String>()
                .to_ascii_lowercase()
        })
        .filter(|ext| !ext.is_empty())
        .unwrap_or_else(|| "bin".to_string());

    std::env::temp_dir()
        .join("gmed-upload-scan")
        .join(format!("{}.{}", Uuid::new_v4(), ext))
}

fn run_scan_command(path: &Path, is_production: bool) -> Result<FileScanOutcome, String> {
    for scanner in ["clamdscan", "clamscan"] {
        match crate::subprocess::sanitized_std_command(scanner)
            .arg("--no-summary")
            .arg(path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(mut child) => {
                let started = Instant::now();
                loop {
                    match child.try_wait() {
                        Ok(Some(status)) if status.success() => {
                            return Ok(FileScanOutcome::Clean);
                        }
                        Ok(Some(status)) if status.code() == Some(1) => {
                            return Err(MALWARE_FOUND.to_string());
                        }
                        Ok(Some(_)) => return Err(format!("{scanner} failed to scan upload")),
                        Ok(None) if started.elapsed() < Duration::from_secs(30) => {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        Ok(None) => {
                            let _ = child.kill();
                            let _ = child.wait();
                            return Err(format!("{scanner} timed out while scanning upload"));
                        }
                        Err(error) => {
                            let _ = child.kill();
                            return Err(format!("Failed to wait for {scanner}: {error}"));
                        }
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("Failed to launch {scanner}: {error}")),
        }
    }

    if scanner_required(is_production) {
        Err(
            "Malware scanner is required but neither clamdscan nor clamscan is available"
                .to_string(),
        )
    } else {
        Ok(FileScanOutcome::Skipped)
    }
}

#[cfg(test)]
mod tests {
    use super::build_temp_scan_path;

    #[test]
    fn the_staged_copy_of_a_long_name_fits_on_disk() {
        let name = format!("{}.pdf", "Befund".repeat(60));
        let path = build_temp_scan_path(Some(&name));
        let file_name = path.file_name().unwrap().to_str().unwrap();
        assert!(file_name.len() <= 255, "{}", file_name.len());
        assert!(file_name.ends_with(".pdf"));
    }
}
