//! Reads the machine readable zone of an uploaded identity document (image
//! or PDF) with the OCR tools of this server: `tesseract`, and `pdftoppm`
//! for a PDF. The file never leaves the host; it lives in a private
//! temporary directory for the run and is removed after it.
//!
//! The zone holds neither the date of issue nor the issuing authority: once
//! a zone is found, the printed part of the page is read too (plain OCR with
//! word positions, see [`crate::services::identity_visual`]).
//!
//! Nothing read is logged or stored here: the caller offers it to staff as a
//! proposal (see [`crate::services::mrz`]).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use chrono::NaiveDate;
use tokio::io::AsyncReadExt as _;
use uuid::Uuid;

use crate::routes::documents::{create_private_ocr_temp_file, document_ocr_semaphore};
use crate::services::identity_visual::{self, VisualData, Word};
use crate::services::mrz::{self, MrzData};

/// Maximum input scan size accepted for local identity OCR.
const MAX_IDENTITY_OCR_BYTES: usize = 25 * 1024 * 1024;
/// Maximum stdout bytes accepted from `tesseract` / `pdftoppm`.
const MAX_OCR_STDOUT_BYTES: usize = 4 * 1024 * 1024;
/// The pages of a PDF that are looked at: the data page is the first or second.
const MAX_PDF_PAGES: u32 = 3;
/// The whole run of one file, all pages and passes.
const RUN_TIMEOUT: Duration = Duration::from_secs(75);
/// The zone's alphabet; nothing else is on those lines.
const MRZ_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789<";
/// The passes tried in turn until every check digit holds: a page
/// segmentation mode (6: one block of text, 1: automatic with orientation
/// detection for a scan lying on its side or upside down, 11: sparse text)
/// and a thresholding method (0: global, 2: local — a tinted document on a
/// white sheet reads only with the local one). A pass takes well under a
/// second per page.
const PASSES: [(&str, &str); 6] = [
    ("6", "0"),
    ("6", "2"),
    ("1", "2"),
    ("1", "0"),
    ("11", "2"),
    ("11", "0"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecognitionError {
    /// Neither a PDF nor an image this server reads.
    UnsupportedFile,
    /// The OCR tools are not installed on this host.
    Unavailable,
    /// The tools ran out of time or failed.
    Failed,
}

/// The file type by its first bytes; the extension for the temporary file.
/// A PDF may carry a few bytes before its `%PDF-` header (the format allows
/// it within the first 1024 bytes, and readers accept it).
fn file_extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [b'%', b'P', b'D', b'F', ..] => Some("pdf"),
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [b'I', b'I', 0x2A, 0x00, ..] | [b'M', b'M', 0x00, 0x2A, ..] => Some("tiff"),
        [b'B', b'M', ..] => Some("bmp"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        _ => bytes[..bytes.len().min(1024)]
            .windows(5)
            .any(|window| window == b"%PDF-")
            .then_some("pdf"),
    }
}

async fn run(
    mut command: tokio::process::Command,
    deadline: tokio::time::Instant,
    tool: &'static str,
) -> Result<Option<Vec<u8>>, RecognitionError> {
    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
    if remaining.is_zero() {
        return Err(RecognitionError::Failed);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(RecognitionError::Unavailable);
        }
        Err(error) => {
            tracing::warn!(error = %error, tool, "identity recognition tool failed to start");
            return Err(RecognitionError::Failed);
        }
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill().await;
        return Err(RecognitionError::Failed);
    };
    let read_and_wait = async {
        let mut buf = Vec::new();
        let mut limited = stdout.take((MAX_OCR_STDOUT_BYTES as u64) + 1);
        limited.read_to_end(&mut buf).await?;
        if buf.len() > MAX_OCR_STDOUT_BYTES {
            let _ = child.kill().await;
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "ocr stdout exceeded limit",
            ));
        }
        let status = child.wait().await?;
        Ok::<_, std::io::Error>((status, buf))
    };
    match tokio::time::timeout(remaining, read_and_wait).await {
        Ok(Ok((status, buf))) if status.success() => Ok(Some(buf)),
        // The tool refused this input or this mode: the next pass may do.
        Ok(Ok(_)) => Ok(None),
        Ok(Err(error)) if error.kind() == std::io::ErrorKind::InvalidData => {
            tracing::warn!(tool, "identity recognition output exceeded byte limit");
            Err(RecognitionError::Failed)
        }
        Ok(Err(error)) => {
            tracing::warn!(error = %error, tool, "identity recognition tool failed");
            Err(RecognitionError::Failed)
        }
        Err(_) => {
            let _ = child.kill().await;
            tracing::warn!(tool, "identity recognition timed out");
            Err(RecognitionError::Failed)
        }
    }
}

/// The pages of a PDF as images, in page order.
async fn pdf_pages(
    pdf: &Path,
    work_dir: &Path,
    deadline: tokio::time::Instant,
) -> Result<Vec<PathBuf>, RecognitionError> {
    let mut command = tokio::process::Command::new("pdftoppm");
    command
        .arg("-r")
        .arg("300")
        .arg("-scale-to")
        .arg("3508")
        .arg("-gray")
        .arg("-png")
        .arg("-f")
        .arg("1")
        .arg("-l")
        .arg(MAX_PDF_PAGES.to_string())
        .arg(pdf)
        .arg(work_dir.join("page"));
    if run(command, deadline, "pdftoppm").await?.is_none() {
        return Err(RecognitionError::Failed);
    }
    let mut pages = Vec::new();
    let mut entries = tokio::fs::read_dir(work_dir)
        .await
        .map_err(|_| RecognitionError::Failed)?;
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|_| RecognitionError::Failed)?
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("page") && name.ends_with(".png") {
            pages.push(entry.path());
        }
    }
    // pdftoppm zero-pads page numbers, so the name order is the page order.
    pages.sort();
    Ok(pages)
}

/// The text of one image in one pass, limited to the zone's alphabet;
/// `None` when the pass does not run on this host or image.
async fn ocr(
    image: &Path,
    mode: &str,
    thresholding: &str,
    deadline: tokio::time::Instant,
) -> Result<Option<String>, RecognitionError> {
    let mut command = tokio::process::Command::new("tesseract");
    command
        .env("OMP_THREAD_LIMIT", "1")
        .arg(image)
        .arg("stdout")
        .arg("--oem")
        .arg("1")
        .arg("--psm")
        .arg(mode)
        .arg("-l")
        .arg("eng")
        .arg("-c")
        .arg(format!("tessedit_char_whitelist={MRZ_ALPHABET}"))
        .arg("-c")
        .arg("load_system_dawg=0")
        .arg("-c")
        .arg("load_freq_dawg=0")
        .arg("-c")
        .arg(format!("thresholding_method={thresholding}"));
    Ok(run(command, deadline, "tesseract")
        .await?
        .map(|stdout| String::from_utf8_lossy(&stdout).into_owned()))
}

/// The words of one image with their boxes, all of the page's text;
/// `None` when the pass does not run on this host or image.
async fn ocr_words(
    image: &Path,
    mode: &str,
    thresholding: &str,
    deadline: tokio::time::Instant,
) -> Result<Option<Vec<Word>>, RecognitionError> {
    // German labels and umlauts read better with the German model; a host
    // without it reads with the English one.
    for languages in ["eng+deu", "eng"] {
        let mut command = tokio::process::Command::new("tesseract");
        command
            .env("OMP_THREAD_LIMIT", "1")
            .arg(image)
            .arg("stdout")
            .arg("--oem")
            .arg("1")
            .arg("--psm")
            .arg(mode)
            .arg("-l")
            .arg(languages)
            .arg("-c")
            .arg(format!("thresholding_method={thresholding}"))
            .arg("tsv");
        if let Some(stdout) = run(command, deadline, "tesseract").await? {
            return Ok(Some(identity_visual::words_of_tsv(
                &String::from_utf8_lossy(&stdout),
            )));
        }
    }
    Ok(None)
}

/// The date of issue and the authority from the printed part: the page of
/// the zone first (as a page, then as sparse text), then the other pages
/// once — an ID card carries them on the other side. A pass that fails or
/// runs out of time ends the search; the zone's values stand without them.
async fn read_visual(
    images: &[PathBuf],
    zone_image: usize,
    zone_mode: &str,
    thresholding: &str,
    data: &MrzData,
    today: NaiveDate,
    deadline: tokio::time::Instant,
) -> VisualData {
    // The zone read only with orientation detection: the page is turned.
    let modes: [&str; 2] = if zone_mode == "1" {
        ["1", "12"]
    } else {
        ["3", "11"]
    };
    let mut visual = VisualData::default();
    let order =
        std::iter::once(zone_image).chain((0..images.len()).filter(|index| *index != zone_image));
    for index in order {
        let passes = if index == zone_image {
            &modes[..]
        } else {
            &modes[..1]
        };
        for mode in passes {
            match ocr_words(&images[index], mode, thresholding, deadline).await {
                Ok(Some(words)) => visual.merge(identity_visual::read(
                    &words,
                    data.birth_date,
                    data.valid_until,
                    today,
                )),
                Ok(None) => {}
                Err(_) => return visual,
            }
            if visual.complete() && visual.issued_on_confirmed {
                return visual;
            }
        }
    }
    visual
}

async fn read_images(
    images: &[PathBuf],
    today: NaiveDate,
    deadline: tokio::time::Instant,
) -> Result<Option<MrzData>, RecognitionError> {
    // The best zone with where and how it was read.
    let mut best: Option<(MrzData, usize, &str, &str)> = None;
    'pages: for (index, image) in images.iter().enumerate() {
        for (mode, thresholding) in PASSES {
            let Some(text) = ocr(image, mode, thresholding, deadline).await? else {
                continue;
            };
            let Some(found) = mrz::read(&text, today) else {
                continue;
            };
            let all = found.checks.all();
            if best
                .as_ref()
                .is_none_or(|(current, ..)| found.checks.passed() > current.checks.passed())
            {
                best = Some((found, index, mode, thresholding));
            }
            if all {
                break 'pages;
            }
        }
    }
    let Some((mut data, index, mode, thresholding)) = best else {
        return Ok(None);
    };
    data.visual = read_visual(images, index, mode, thresholding, &data, today, deadline).await;
    Ok(Some(data))
}

fn create_private_dir(path: &Path) -> std::io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The zone of the document in `bytes`: `Ok(None)` when no zone is found.
/// A zone whose check digits do not all hold is returned as read, with the
/// checks that failed; the caller warns and leaves the entry to staff.
pub(crate) async fn recognize(
    bytes: &[u8],
    today: NaiveDate,
) -> Result<Option<MrzData>, RecognitionError> {
    if bytes.is_empty() || bytes.len() > MAX_IDENTITY_OCR_BYTES {
        return Err(RecognitionError::UnsupportedFile);
    }
    let extension = file_extension(bytes).ok_or(RecognitionError::UnsupportedFile)?;
    let deadline = tokio::time::Instant::now() + RUN_TIMEOUT;
    let _permit = tokio::time::timeout(RUN_TIMEOUT, document_ocr_semaphore().acquire())
        .await
        .map_err(|_| RecognitionError::Failed)?
        .map_err(|_| RecognitionError::Unavailable)?;

    let work_dir = std::env::temp_dir().join(format!("gmed-id-ocr-{}", Uuid::new_v4()));
    create_private_dir(&work_dir).map_err(|_| RecognitionError::Failed)?;
    let _cleanup = TempDirGuard(work_dir.clone());
    let source = work_dir.join(format!("source.{extension}"));
    create_private_ocr_temp_file(&source).map_err(|_| RecognitionError::Failed)?;
    tokio::fs::write(&source, bytes)
        .await
        .map_err(|_| RecognitionError::Failed)?;
    let images = if extension == "pdf" {
        pdf_pages(&source, &work_dir, deadline).await?
    } else {
        vec![source]
    };
    read_images(&images, today, deadline).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_types_are_told_by_their_first_bytes() {
        assert_eq!(file_extension(b"%PDF-1.7 ..."), Some("pdf"));
        assert_eq!(file_extension(&[0x89, b'P', b'N', b'G', 0x0D]), Some("png"));
        assert_eq!(file_extension(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(file_extension(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(file_extension(b"\xEF\xBB\xBF\n%PDF-1.4 ..."), Some("pdf"));
        // A text file named «….pdf» (QA 2026-11-11, B-11) is no PDF.
        assert_eq!(file_extension(b"GMED live E2E lead fixture\n"), None);
        assert_eq!(file_extension(b"PK\x03\x04"), None);
        assert_eq!(file_extension(b""), None);
    }

    #[tokio::test]
    async fn a_file_that_is_no_scan_is_refused_before_any_tool_runs() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        assert_eq!(
            recognize(b"plain text", today).await,
            Err(RecognitionError::UnsupportedFile)
        );
        assert_eq!(
            recognize(b"", today).await,
            Err(RecognitionError::UnsupportedFile)
        );
    }

    #[tokio::test]
    async fn oversized_file_is_refused_before_any_tool_runs() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        let mut huge = vec![0u8; MAX_IDENTITY_OCR_BYTES + 1];
        huge[..5].copy_from_slice(b"%PDF-");
        assert_eq!(
            recognize(&huge, today).await,
            Err(RecognitionError::UnsupportedFile)
        );
    }
}
