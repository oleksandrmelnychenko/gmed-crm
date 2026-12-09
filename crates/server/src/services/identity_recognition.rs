//! Reads the machine readable zone of an uploaded identity document (image
//! or PDF) with local pure-Rust preprocessing and `tesseract` (+ `pdftoppm` for
//! PDFs). The file never leaves the host; temporary files live in a private
//! directory for the run and are removed on drop.
//!
//! Pipeline stages:
//! 1. Decode with strict pixel/memory limits and apply JPEG EXIF orientation.
//! 2. Fast cropped MRZ-strip OCR across all pages upright (0 deg): detects MRZ
//!    strips anywhere on the page (including upper-half A4 flatbed scans),
//!    auto-deskews tilt (-8..+8 deg), isolates black ink from colored security
//!    guilloche (`max(R,G,B)`), flattens uneven lighting, upscales to optimal
//!    OCR-B height with a white quiet zone, and runs `ocrb` (when installed)
//!    and/or `eng` with MRZ whitelist.
//! 3. If not yet verified with full Line 1, checks 180/90/270 deg rotated MRZ
//!    strips in memory (takes milliseconds per rotation).
//! 4. Deep fallback to full-page OCR (`--psm 6`, `--psm 1`, `--psm 11`) only if
//!    strip passes did not yield a complete verified reading.
//! 5. Once MRZ is found, rotates the winning page upright, flattens lighting,
//!    and reads printed visual fields (`issued_on`, `issuing_authority`) using
//!    country-aware Tesseract language packs (`eng+deu`, `eng+ukr`, `eng+rus`).
//!
//! Nothing read is logged or stored here: the caller offers it to staff as a
//! proposal (see [`crate::services::mrz`]).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use chrono::NaiveDate;
use image::{DynamicImage, GrayImage};
use tokio::io::AsyncReadExt as _;
use uuid::Uuid;

use crate::routes::documents::{create_private_ocr_temp_file, document_ocr_semaphore};
use crate::services::identity_preprocess::{
    self, Orientation, ink_isolated_gray, locate_mrz_crops, prepare_mrz_strip, prepare_visual_page,
};
use crate::services::identity_visual::{self, VisualData, Word};
use crate::services::mrz::{self, MrzData};

/// Maximum input scan size accepted for local identity OCR.
const MAX_IDENTITY_OCR_BYTES: usize = 25 * 1024 * 1024;
/// Maximum stdout bytes accepted from `tesseract` / `pdftoppm`.
const MAX_OCR_STDOUT_BYTES: usize = 4 * 1024 * 1024;
/// Pages inspected in a PDF: covers multi-page uploads where the data page
/// sits after cover or visa pages.
const MAX_PDF_PAGES: u32 = 5;
/// The whole run of one file, all pages and passes.
const RUN_TIMEOUT: Duration = Duration::from_secs(75);
/// The zone's alphabet; nothing else is on those lines.
const MRZ_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789<";
/// Full-page fallback passes used only when fast MRZ strip crops did not yield
/// a complete verified reading.
const FALLBACK_PASSES: [(&str, &str); 4] = [("6", "0"), ("6", "2"), ("1", "2"), ("11", "2")];

static HAS_OCRB_LANG: OnceLock<bool> = OnceLock::new();

fn tesseract_has_ocrb() -> bool {
    *HAS_OCRB_LANG.get_or_init(|| {
        crate::subprocess::sanitized_std_command("tesseract")
            .arg("--list-langs")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|out| out.status.success())
            .is_some_and(|out| {
                String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .any(|line| line.trim() == "ocrb")
            })
    })
}

fn mrz_language_order() -> &'static [&'static str] {
    if tesseract_has_ocrb() {
        &["ocrb", "eng"]
    } else {
        &["eng"]
    }
}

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

/// The pages of a PDF as color PNG images (preserving RGB channels so colored
/// security guilloche can be suppressed during preprocessing), in page order.
async fn pdf_pages(
    pdf: &Path,
    work_dir: &Path,
    deadline: tokio::time::Instant,
) -> Result<Vec<PathBuf>, RecognitionError> {
    let mut command = crate::subprocess::sanitized_tokio_command("pdftoppm");
    command
        .arg("-r")
        .arg("250")
        .arg("-scale-to")
        .arg("2600")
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

/// Write a grayscale image into the private working directory as a PNG.
fn save_gray_png(image: &GrayImage, path: &Path) -> Result<(), RecognitionError> {
    create_private_ocr_temp_file(path).map_err(|_| RecognitionError::Failed)?;
    image.save(path).map_err(|_| RecognitionError::Failed)
}

/// The text of one image in one pass, limited to the zone's alphabet;
/// `None` when the pass does not run on this host or image.
async fn ocr_mrz(
    image: &Path,
    lang: &str,
    mode: &str,
    thresholding: &str,
    deadline: tokio::time::Instant,
) -> Result<Option<String>, RecognitionError> {
    let mut command = crate::subprocess::sanitized_tokio_command("tesseract");
    command
        .env("OMP_THREAD_LIMIT", "1")
        .arg(image)
        .arg("stdout")
        .arg("--oem")
        .arg("1")
        .arg("--psm")
        .arg(mode)
        .arg("-l")
        .arg(lang)
        .arg("-c")
        .arg(format!("tessedit_char_whitelist={MRZ_ALPHABET}"))
        .arg("-c")
        .arg("load_system_dawg=0")
        .arg("-c")
        .arg("load_freq_dawg=0")
        .arg("-c")
        .arg("language_model_penalty_non_dict_word=0")
        .arg("-c")
        .arg("language_model_penalty_non_freq_dict_word=0")
        .arg("-c")
        .arg("user_defined_dpi=300")
        .arg("-c")
        .arg(format!("thresholding_method={thresholding}"));
    Ok(run(command, deadline, "tesseract")
        .await?
        .map(|stdout| String::from_utf8_lossy(&stdout).into_owned()))
}

fn visual_language_order(issuing_country: Option<&str>) -> &'static [&'static str] {
    match issuing_country {
        Some("UA") => &["eng+ukr", "eng+deu", "eng"],
        Some("RU") => &["eng+rus", "eng+deu", "eng"],
        _ => &["eng+deu", "eng"],
    }
}

/// The words of one image with their boxes, all of the page's text;
/// `None` when the pass does not run on this host or image.
async fn ocr_words(
    image: &Path,
    mode: &str,
    thresholding: &str,
    languages: &[&str],
    deadline: tokio::time::Instant,
) -> Result<Option<Vec<Word>>, RecognitionError> {
    for &lang in languages {
        let mut command = crate::subprocess::sanitized_tokio_command("tesseract");
        command
            .env("OMP_THREAD_LIMIT", "1")
            .arg(image)
            .arg("stdout")
            .arg("--oem")
            .arg("1")
            .arg("--psm")
            .arg(mode)
            .arg("-l")
            .arg(lang)
            .arg("-c")
            .arg("user_defined_dpi=300")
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

struct PageSource {
    raw_path: PathBuf,
    decoded: Option<DynamicImage>,
}

struct WinningMrz {
    data: MrzData,
    page_index: usize,
    orientation: Orientation,
    used_osd: bool,
}

fn update_best(
    best: &mut Option<WinningMrz>,
    candidate: MrzData,
    page_index: usize,
    orientation: Orientation,
    used_osd: bool,
) {
    if let Some(current) = best.as_mut() {
        // Fuse clean Line 1 fields across passes that verified the exact same document.
        current.data.merge_line1_from(&candidate);
        if candidate.quality_score() > current.data.quality_score() {
            let mut next = candidate;
            next.merge_line1_from(&current.data);
            *current = WinningMrz {
                data: next,
                page_index,
                orientation,
                used_osd,
            };
        }
    } else {
        *best = Some(WinningMrz {
            data: candidate,
            page_index,
            orientation,
            used_osd,
        });
    }
}

struct StripScanContext<'a> {
    work_dir: &'a Path,
    today: NaiveDate,
    deadline: tokio::time::Instant,
    best: &'a mut Option<WinningMrz>,
    counter: &'a mut usize,
}

/// Evaluate preprocessed MRZ candidate strips for one page at one orientation.
async fn scan_orientation_strips(
    oriented: &DynamicImage,
    page_index: usize,
    orientation: Orientation,
    ctx: &mut StripScanContext<'_>,
) -> Result<bool, RecognitionError> {
    let luma = oriented.to_luma8();
    let ink_page = ink_isolated_gray(oriented);
    let detect_source = ink_page.as_ref().unwrap_or(&luma);
    let crops = locate_mrz_crops(detect_source);
    let langs = mrz_language_order();

    for crop in crops {
        if tokio::time::Instant::now() >= ctx.deadline {
            break;
        }
        let strip = prepare_mrz_strip(&luma, ink_page.as_ref(), crop);

        // Order variants for maximum speed on real passports:
        // 1. Ink-isolated grayscale (erases colored guilloche instantly) if color
        // 2. Flattened contrast-stretched grayscale (upright pass; skipped on rotated
        //    exploratory passes when ink-isolated already exists to keep multi-page
        //    rotated PDFs fast)
        // 3. Adaptive binarized (defeats strong shadows / glare)
        let mut variants: Vec<&GrayImage> = Vec::with_capacity(3);
        if let Some(ink) = strip.ink_isolated.as_ref() {
            variants.push(ink);
            if orientation == Orientation::Deg0 {
                variants.push(&strip.flattened);
            }
        } else {
            variants.push(&strip.flattened);
        }
        variants.push(&strip.binarized);

        for (variant_idx, variant) in variants.into_iter().enumerate() {
            *ctx.counter += 1;
            let strip_path = ctx.work_dir.join(format!("strip-{}.png", *ctx.counter));
            if save_gray_png(variant, &strip_path).is_err() {
                continue;
            }
            let mut primary_has_text = true;
            for (lang_idx, &lang) in langs.iter().enumerate() {
                if lang_idx > 0 && !primary_has_text {
                    break;
                }
                if let Some(text) = ocr_mrz(&strip_path, lang, "6", "0", ctx.deadline).await? {
                    if lang_idx == 0 {
                        let mrz_chars = text
                            .chars()
                            .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '<')
                            .count();
                        primary_has_text = mrz_chars >= 16;
                    }
                    if let Some(found) = mrz::read(&text, ctx.today) {
                        let got_all = found.checks.all();
                        update_best(ctx.best, found, page_index, orientation, false);
                        if ctx
                            .best
                            .as_ref()
                            .is_some_and(|win| win.data.is_complete_verified())
                        {
                            let _ = std::fs::remove_file(&strip_path);
                            return Ok(true);
                        }
                        // If primary model already got 4/4 check digits, try secondary
                        // model only on this same strip to see if Line 1 cleans up.
                        if got_all {
                            continue;
                        }
                    }
                }
            }
            // When the strip includes nearby signature/hologram graphics (common
            // on fallback bottom-40% crops of Ukrainian passports/ID cards),
            // `--psm 4` (variable-size column) often separates MRZ lines that
            // `--psm 6` merged with visual noise.
            if variant_idx == 0
                && primary_has_text
                && !ctx
                    .best
                    .as_ref()
                    .is_some_and(|win| win.data.is_complete_verified())
                && let Some(&primary_lang) = langs.first()
                && let Some(text) =
                    ocr_mrz(&strip_path, primary_lang, "4", "0", ctx.deadline).await?
                && let Some(found) = mrz::read(&text, ctx.today)
            {
                update_best(ctx.best, found, page_index, orientation, false);
                if ctx
                    .best
                    .as_ref()
                    .is_some_and(|win| win.data.is_complete_verified())
                {
                    let _ = std::fs::remove_file(&strip_path);
                    return Ok(true);
                }
            }
            let _ = std::fs::remove_file(&strip_path);
        }
    }
    Ok(false)
}

/// Read printed visual fields (`issued_on`, `issuing_authority`) from the
/// upright-oriented, background-flattened winning page first, then other pages
/// (for double-sided ID cards).
async fn read_visual(
    pages: &[PageSource],
    win: &WinningMrz,
    work_dir: &Path,
    today: NaiveDate,
    deadline: tokio::time::Instant,
) -> VisualData {
    let modes: [&str; 2] = if win.used_osd {
        ["1", "12"]
    } else {
        ["3", "11"]
    };
    let languages = visual_language_order(win.data.issuing_country.as_deref());
    let mut visual = VisualData::default();
    let order = std::iter::once(win.page_index)
        .chain((0..pages.len()).filter(|index| *index != win.page_index));

    for index in order {
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        let visual_path = if let Some(decoded) = pages[index].decoded.as_ref() {
            let oriented = win.orientation.apply(decoded);
            let prepared = prepare_visual_page(&oriented);
            let path = work_dir.join(format!("visual-{index}.png"));
            if save_gray_png(&prepared, &path).is_ok() {
                path
            } else {
                pages[index].raw_path.clone()
            }
        } else {
            pages[index].raw_path.clone()
        };

        let passes = if index == win.page_index {
            &modes[..]
        } else {
            &modes[..1]
        };
        for mode in passes {
            match ocr_words(&visual_path, mode, "0", languages, deadline).await {
                Ok(Some(words)) => visual.merge(identity_visual::read(
                    &words,
                    win.data.birth_date,
                    win.data.valid_until,
                    today,
                )),
                Ok(None) => {}
                Err(_) => return visual,
            }
            if visual.complete() && visual.issued_on_confirmed && visual.issuing_authority_confident
            {
                return visual;
            }
        }
        // If primary country-specific pack didn't find both fields, try `eng+deu`
        // fallback for bilingual passports (e.g. Ukrainian passport with English labels).
        if !visual.complete()
            && languages.first().copied() != Some("eng+deu")
            && let Ok(Some(words)) = ocr_words(&visual_path, "3", "0", &["eng+deu"], deadline).await
        {
            visual.merge(identity_visual::read(
                &words,
                win.data.birth_date,
                win.data.valid_until,
                today,
            ));
        }
        if visual.complete() && visual.issued_on_confirmed {
            return visual;
        }
    }
    visual
}

async fn read_pages(
    pages: &[PageSource],
    work_dir: &Path,
    today: NaiveDate,
    deadline: tokio::time::Instant,
) -> Result<Option<MrzData>, RecognitionError> {
    let mut best: Option<WinningMrz> = None;
    let mut counter = 0usize;

    // Stage 1: Fast upright (0 deg) MRZ strip scan across ALL pages first so a
    // data page on page 2..5 is found immediately without burning budget on page 1.
    for (index, page) in pages.iter().enumerate() {
        let mut ctx = StripScanContext {
            work_dir,
            today,
            deadline,
            best: &mut best,
            counter: &mut counter,
        };
        if let Some(decoded) = page.decoded.as_ref()
            && scan_orientation_strips(decoded, index, Orientation::Deg0, &mut ctx).await?
        {
            break;
        }
    }

    // Stage 2: Rotated orientations (180, 90, 270 deg) MRZ strips if not yet
    // completely verified.
    if !best
        .as_ref()
        .is_some_and(|win| win.data.is_complete_verified())
    {
        'rotations: for orientation in
            [Orientation::Deg180, Orientation::Deg90, Orientation::Deg270]
        {
            for (index, page) in pages.iter().enumerate() {
                if tokio::time::Instant::now() >= deadline {
                    break 'rotations;
                }
                if let Some(decoded) = page.decoded.as_ref() {
                    let rotated = orientation.apply(decoded);
                    let mut ctx = StripScanContext {
                        work_dir,
                        today,
                        deadline,
                        best: &mut best,
                        counter: &mut counter,
                    };
                    if scan_orientation_strips(&rotated, index, orientation, &mut ctx).await? {
                        break 'rotations;
                    }
                }
            }
        }
    }

    // Stage 3: Deep full-page fallback only if strip scans did not achieve a
    // fully verified reading (covers unusual crops or undecodable formats).
    if !best.as_ref().is_some_and(|win| win.data.checks.all()) {
        let langs = mrz_language_order();
        'fallback: for (index, page) in pages.iter().enumerate() {
            let mut candidates: Vec<(PathBuf, Orientation)> = Vec::new();
            if let Some(decoded) = page.decoded.as_ref() {
                let prepared = prepare_visual_page(decoded);
                let flat_path = work_dir.join(format!("full-flat-{index}.png"));
                if save_gray_png(&prepared, &flat_path).is_ok() {
                    candidates.push((flat_path, Orientation::Deg0));
                }
            }
            candidates.push((page.raw_path.clone(), Orientation::Deg0));

            for (path, orientation) in candidates {
                for (mode, thresholding) in FALLBACK_PASSES {
                    if tokio::time::Instant::now() >= deadline {
                        break 'fallback;
                    }
                    for &lang in langs {
                        let Some(text) = ocr_mrz(&path, lang, mode, thresholding, deadline).await?
                        else {
                            continue;
                        };
                        let Some(found) = mrz::read(&text, today) else {
                            continue;
                        };
                        update_best(&mut best, found, index, orientation, mode == "1");
                        if best.as_ref().is_some_and(|win| win.data.checks.all()) {
                            break 'fallback;
                        }
                    }
                }
            }
        }
    }

    let Some(mut win) = best else {
        return Ok(None);
    };
    win.data.visual = read_visual(pages, &win, work_dir, today, deadline).await;
    Ok(Some(win.data))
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

    let page_paths = if extension == "pdf" {
        pdf_pages(&source, &work_dir, deadline).await?
    } else {
        vec![source]
    };

    let mut pages = Vec::with_capacity(page_paths.len());
    for path in page_paths {
        let page_bytes = tokio::fs::read(&path)
            .await
            .map_err(|_| RecognitionError::Failed)?;
        let decoded =
            tokio::task::spawn_blocking(move || identity_preprocess::decode_bounded(&page_bytes))
                .await
                .ok()
                .flatten();
        pages.push(PageSource {
            raw_path: path,
            decoded,
        });
    }

    read_pages(&pages, &work_dir, today, deadline).await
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
