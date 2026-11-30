//! Pure-Rust image preprocessing for identity document OCR (passports, ID cards,
//! residence permits).
//!
//! Real-world uploads are often rotated phone photos (EXIF or 90/180/270 deg),
//! flatbed A4 scans where the passport sits in only part of the sheet, slightly
//! tilted (1-6 deg), unevenly lit with shadows/glare, or printed over colored
//! guilloche security backgrounds. This module prepares clean, deskewed,
//! high-contrast MRZ strip candidates and upright full-page images for Tesseract
//! without spawning extra external tools or sending bytes off-host.

use std::io::Cursor;

use image::{
    DynamicImage, GrayImage, ImageReader, Limits, Luma,
    imageops::{self, FilterType},
};

const MAX_DECODE_DIMENSION: u32 = 10_000;
const MAX_DECODE_PIXELS: u64 = 40_000_000;
const MAX_DECODE_ALLOC_BYTES: u64 = 192 * 1024 * 1024;
/// Bound working image size so phone 12-48 MP photos stay fast and clean.
const MAX_WORKING_LONG_EDGE: u32 = 2400;
const QUIET_BORDER_PX: u32 = 32;
const TARGET_STRIP_WIDTH: u32 = 1800;
const MAX_STRIP_WIDTH: u32 = 2600;
const MAX_STRIP_HEIGHT: u32 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Orientation {
    Deg0,
    Deg180,
    Deg90,
    Deg270,
}

impl Orientation {
    pub(crate) fn apply(self, image: &DynamicImage) -> DynamicImage {
        match self {
            Self::Deg0 => image.clone(),
            Self::Deg90 => image.rotate90(),
            Self::Deg180 => image.rotate180(),
            Self::Deg270 => image.rotate270(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CropBox {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Prepared variants for one candidate MRZ strip (all already deskewed, scaled,
/// and padded with a clean white quiet-zone border).
pub(crate) struct PreparedStrip {
    /// Background-flattened contrast-stretched grayscale (best general LSTM input).
    pub flattened: GrayImage,
    /// Local adaptive binarized image with speckle removal (defeats shadows/glare).
    pub binarized: GrayImage,
    /// Optional max-RGB ink-isolated strip (suppresses colored security guilloche).
    pub ink_isolated: Option<GrayImage>,
}

/// Safely decode an image from raw bytes with strict pixel/memory limits,
/// apply JPEG EXIF orientation if present, and bound the working resolution.
pub(crate) fn decode_bounded(bytes: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODE_DIMENSION);
    limits.max_image_height = Some(MAX_DECODE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    reader.limits(limits.clone());

    let (width, height) = reader.into_dimensions().ok()?;
    if width == 0
        || height == 0
        || u64::from(width).saturating_mul(u64::from(height)) > MAX_DECODE_PIXELS
    {
        return None;
    }

    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits);
    let mut img = reader.decode().ok()?;

    if let Some(exif_orientation) = read_jpeg_exif_orientation(bytes) {
        img = apply_exif_orientation(img, exif_orientation);
    }

    let long_edge = img.width().max(img.height());
    if long_edge > MAX_WORKING_LONG_EDGE {
        let scale = f64::from(MAX_WORKING_LONG_EDGE) / f64::from(long_edge);
        let new_w = ((f64::from(img.width()) * scale).round() as u32).max(1);
        let new_h = ((f64::from(img.height()) * scale).round() as u32).max(1);
        img = img.resize_exact(new_w, new_h, FilterType::Triangle);
    }

    Some(img)
}

/// Read JPEG EXIF orientation tag (0x0112, values 1..=8) without extra crates.
pub(crate) fn read_jpeg_exif_orientation(bytes: &[u8]) -> Option<u16> {
    if bytes.len() < 12 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    while pos + 4 <= bytes.len() {
        if bytes[pos] != 0xFF {
            return None;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            return None;
        }
        let marker = bytes[pos];
        pos += 1;
        // Start of Scan or End of Image: metadata headers are over.
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        if pos + 2 > bytes.len() {
            return None;
        }
        let segment_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if segment_len < 2 || pos + segment_len > bytes.len() {
            return None;
        }
        if marker == 0xE1 && segment_len >= 16 {
            let segment = &bytes[pos + 2..pos + segment_len];
            if segment.starts_with(b"Exif\0\0") {
                return parse_tiff_orientation(&segment[6..]);
            }
        }
        pos += segment_len;
    }
    None
}

fn parse_tiff_orientation(tiff: &[u8]) -> Option<u16> {
    if tiff.len() < 8 {
        return None;
    }
    let little_endian = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let read_u16 = |offset: usize| -> Option<u16> {
        let slice = tiff.get(offset..offset + 2)?;
        Some(if little_endian {
            u16::from_le_bytes([slice[0], slice[1]])
        } else {
            u16::from_be_bytes([slice[0], slice[1]])
        })
    };
    let read_u32 = |offset: usize| -> Option<u32> {
        let slice = tiff.get(offset..offset + 4)?;
        Some(if little_endian {
            u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
        } else {
            u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]])
        })
    };
    if read_u16(2)? != 42 {
        return None;
    }
    let ifd_offset = read_u32(4)? as usize;
    let count = read_u16(ifd_offset)? as usize;
    let max_entries = count.min(128);
    for idx in 0..max_entries {
        let entry = ifd_offset.checked_add(2)?.checked_add(idx * 12)?;
        let tag = read_u16(entry)?;
        if tag == 0x0112 {
            let value = read_u16(entry + 8)?;
            return (1..=8).contains(&value).then_some(value);
        }
    }
    None
}

fn apply_exif_orientation(img: DynamicImage, orientation: u16) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

/// Extract max(R, G, B) ink-isolation channel when the image has meaningful
/// color. Colored security guilloche and watermarks are bright in at least one
/// channel, whereas black laser-engraved MRZ ink is dark in all three channels.
pub(crate) fn ink_isolated_gray(img: &DynamicImage) -> Option<GrayImage> {
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    let raw = rgb.as_raw();
    let mut colorful = 0usize;
    let mut sampled = 0usize;
    let step = ((raw.len() / 3) / 4096).max(1) * 3;
    let mut idx = 0usize;
    while idx + 2 < raw.len() {
        let r = raw[idx];
        let g = raw[idx + 1];
        let b = raw[idx + 2];
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        if max_c - min_c >= 24 {
            colorful += 1;
        }
        sampled += 1;
        idx += step;
    }
    if sampled == 0 || colorful * 100 < sampled * 3 {
        return None;
    }

    let mut out = Vec::with_capacity((w as usize) * (h as usize));
    for px in raw.as_chunks::<3>().0 {
        out.push(px[0].max(px[1]).max(px[2]));
    }
    GrayImage::from_raw(w, h, out)
}

/// O(1)-per-box summed area table for fast local background estimation and
/// adaptive thresholding.
struct IntegralImage {
    stride: usize,
    width: usize,
    height: usize,
    sum: Vec<u64>,
}

impl IntegralImage {
    fn from_gray(gray: &GrayImage) -> Self {
        let width = gray.width() as usize;
        let height = gray.height() as usize;
        let stride = width + 1;
        let mut sum = vec![0u64; stride * (height + 1)];
        let raw = gray.as_raw();
        for y in 0..height {
            let mut row_acc = 0u64;
            let src_row = &raw[y * width..(y + 1) * width];
            let prev_off = y * stride;
            let curr_off = (y + 1) * stride;
            for x in 0..width {
                row_acc += u64::from(src_row[x]);
                sum[curr_off + x + 1] = sum[prev_off + x + 1] + row_acc;
            }
        }
        Self {
            stride,
            width,
            height,
            sum,
        }
    }

    #[inline]
    fn box_mean(&self, x: usize, y: usize, radius: usize) -> u8 {
        let x0 = x.saturating_sub(radius);
        let y0 = y.saturating_sub(radius);
        let x1 = (x + radius + 1).min(self.width);
        let y1 = (y + radius + 1).min(self.height);
        let area = ((x1 - x0) * (y1 - y0)).max(1) as u64;
        let s = self.sum[y1 * self.stride + x1] + self.sum[y0 * self.stride + x0]
            - self.sum[y0 * self.stride + x1]
            - self.sum[y1 * self.stride + x0];
        (s / area).min(255) as u8
    }
}

/// Remove uneven illumination/shadows by subtracting the local background mean
/// and stretching dark ink strokes cleanly into `[0, 255]`.
pub(crate) fn flatten_background(gray: &GrayImage, radius: usize) -> GrayImage {
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    if w == 0 || h == 0 {
        return gray.clone();
    }
    let integral = IntegralImage::from_gray(gray);
    let raw = gray.as_raw();
    let mut diffs = vec![0u8; w * h];
    let mut hist = [0u32; 256];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mean = integral.box_mean(x, y, radius);
            let px = raw[row + x];
            let diff = mean.saturating_sub(px);
            diffs[row + x] = diff;
            hist[diff as usize] += 1;
        }
    }
    // Find the 99.3rd percentile ink depth so contrast stretch ignores outliers
    // while pulling faint gray/polycarbonate laser MRZ strokes up to solid black.
    // Cap `p_hi` at 96 so high-contrast dark-table borders around a photographed
    // passport never crush the contrast of faint polycarbonate text inside the page.
    let total = (w * h) as u32;
    let target = ((u64::from(total) * 993) / 1000) as u32;
    let mut acc = 0u32;
    let mut p_hi = 36u32;
    for (level, count) in hist.iter().enumerate() {
        acc += *count;
        if acc >= target {
            p_hi = (level as u32).clamp(20, 96);
            break;
        }
    }
    let out: Vec<u8> = diffs
        .into_iter()
        .map(|d| {
            // Suppress low-amplitude paper/polycarbonate grain (< 4) to pure white.
            let clean = d.saturating_sub(3);
            let scaled = (u32::from(clean) * 255) / p_hi;
            255u8.saturating_sub(scaled.min(255) as u8)
        })
        .collect();
    GrayImage::from_raw(gray.width(), gray.height(), out).unwrap_or_else(|| gray.clone())
}

/// Bradley-Roth local adaptive thresholding + 1-pass isolated-speckle filter.
pub(crate) fn adaptive_threshold(gray: &GrayImage, radius: usize, offset: u8) -> GrayImage {
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    if w == 0 || h == 0 {
        return gray.clone();
    }
    let integral = IntegralImage::from_gray(gray);
    let raw = gray.as_raw();
    let mut bin = vec![255u8; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mean = integral.box_mean(x, y, radius);
            if raw[row + x].saturating_add(offset) < mean {
                bin[row + x] = 0;
            }
        }
    }
    // Remove isolated 1-pixel pepper speckles without eroding OCR-B strokes.
    if w >= 3 && h >= 3 {
        let src = bin.clone();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let idx = y * w + x;
                if src[idx] == 0 {
                    let mut dark_neighbors = 0u8;
                    for dy in [y - 1, y, y + 1] {
                        for dx in [x - 1, x, x + 1] {
                            if (dx != x || dy != y) && src[dy * w + dx] == 0 {
                                dark_neighbors += 1;
                            }
                        }
                    }
                    if dark_neighbors <= 1 {
                        bin[idx] = 255;
                    }
                }
            }
        }
    }
    GrayImage::from_raw(gray.width(), gray.height(), bin).unwrap_or_else(|| gray.clone())
}

/// Locate candidate horizontal MRZ strip bounding boxes anywhere on the page
/// (handles full-frame photos, A4 flatbed scans where the passport sits in the
/// upper or lower half, and credit-card TD1 scans).
pub(crate) fn locate_mrz_crops(gray: &GrayImage) -> Vec<CropBox> {
    let orig_w = gray.width();
    let orig_h = gray.height();
    if orig_w < 80 || orig_h < 40 {
        return vec![CropBox {
            x: 0,
            y: 0,
            width: orig_w,
            height: orig_h,
        }];
    }

    // Downscale to ~800px width for fast, scale-invariant band detection.
    let work_w = orig_w.min(800);
    let scale = f64::from(orig_w) / f64::from(work_w);
    let work_h = ((f64::from(orig_h) / scale).round() as u32).max(20);
    let small = if work_w < orig_w {
        imageops::resize(gray, work_w, work_h, FilterType::Triangle)
    } else {
        gray.clone()
    };

    let w = small.width() as usize;
    let h = small.height() as usize;
    let radius = (w / 50).clamp(8, 18);
    // Contrast-stretch the downscaled work image first so faint polycarbonate
    // laser-engraved MRZ (e.g. Ukrainian biometric passports / ID cards) reaches
    // full dynamic range before row-transition band detection.
    let flat_small = flatten_background(&small, radius);
    let integral = IntegralImage::from_gray(&flat_small);
    let raw = flat_small.as_raw();

    // Per-row horizontal text-edge profile (high transition density + wide span).
    struct RowInfo {
        transitions: u32,
        dark_pixels: u32,
        min_x: usize,
        max_x: usize,
    }
    let mut rows = Vec::with_capacity(h);
    for y in 0..h {
        let off = y * w;
        let mut transitions = 0u32;
        let mut dark_pixels = 0u32;
        let mut min_x = w;
        let mut max_x = 0usize;
        let mut prev_ink = false;
        // Skip outer 1% scanner margin to avoid black flatbed border artifacts.
        let margin = (w / 100).max(1);
        for x in margin..w.saturating_sub(margin) {
            let mean = integral.box_mean(x, y, radius);
            let px = raw[off + x];
            let grad = if x > 0 && x + 1 < w {
                raw[off + x + 1].abs_diff(raw[off + x - 1])
            } else {
                0
            };
            let is_ink =
                mean.saturating_sub(px) >= 24 && (grad >= 18 || mean.saturating_sub(px) >= 48);
            if is_ink {
                dark_pixels += 1;
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
            }
            if is_ink != prev_ink {
                transitions += 1;
                prev_ink = is_ink;
            }
        }
        rows.push(RowInfo {
            transitions,
            dark_pixels,
            min_x,
            max_x,
        });
    }

    // Group active rows into text lines (MRZ lines have many transitions and
    // span a substantial fraction of the document width).
    #[derive(Clone, Copy)]
    struct TextLine {
        y0: usize,
        y1: usize,
        min_x: usize,
        max_x: usize,
        score: u64,
    }
    let mut lines: Vec<TextLine> = Vec::new();
    let mut y = 0usize;
    while y < h {
        if rows[y].transitions >= 22 && rows[y].max_x > rows[y].min_x {
            let y0 = y;
            let mut min_x = rows[y].min_x;
            let mut max_x = rows[y].max_x;
            let mut trans_sum = u64::from(rows[y].transitions);
            let mut dark_sum = u64::from(rows[y].dark_pixels);
            y += 1;
            while y < h && rows[y].transitions >= 16 && rows[y].max_x > rows[y].min_x {
                min_x = min_x.min(rows[y].min_x);
                max_x = max_x.max(rows[y].max_x);
                trans_sum += u64::from(rows[y].transitions);
                dark_sum += u64::from(rows[y].dark_pixels);
                y += 1;
            }
            let lh = y - y0;
            let span = max_x.saturating_sub(min_x);
            // MRZ character height at W=800 is typically 6..48px, spanning >= 28% width.
            if (5..=56).contains(&lh) && span * 100 >= w * 26 && dark_sum > 0 {
                let avg_transitions = trans_sum / (lh as u64);
                lines.push(TextLine {
                    y0,
                    y1: y,
                    min_x,
                    max_x,
                    score: avg_transitions * (span as u64),
                });
            }
        } else {
            y += 1;
        }
    }

    // Find pairs/triples of adjacent parallel text lines with consistent height
    // and horizontal alignment (the signature geometry of TD3/TD2/TD1 MRZ).
    let mut scored_bands: Vec<(u64, CropBox)> = Vec::new();
    for i in 0..lines.len() {
        let first = lines[i];
        let mut group_y0 = first.y0;
        let mut group_y1 = first.y1;
        let mut group_x0 = first.min_x;
        let mut group_x1 = first.max_x;
        let mut group_score = first.score;
        let mut members = 1usize;
        let first_h = (first.y1 - first.y0).max(1);

        for next in lines.iter().skip(i + 1).take(3) {
            let gap = next.y0.saturating_sub(group_y1);
            let next_h = (next.y1 - next.y0).max(1);
            let max_h = first_h.max(next_h);
            let min_h = first_h.min(next_h);
            let overlap = group_x1
                .min(next.max_x)
                .saturating_sub(group_x0.max(next.min_x));
            let min_span = (group_x1 - group_x0).min(next.max_x - next.min_x).max(1);

            if gap <= max_h * 2 + 6 && max_h * 10 <= min_h * 19 && overlap * 100 >= min_span * 55 {
                group_y0 = group_y0.min(next.y0);
                group_y1 = group_y1.max(next.y1);
                group_x0 = group_x0.min(next.min_x);
                group_x1 = group_x1.max(next.max_x);
                group_score += next.score;
                members += 1;
                if members == 3 {
                    break;
                }
            }
        }

        if members >= 2 {
            // Boost bands closer to the lower portion of a page/half-page and
            // strongly prefer 2-3 line groups with wide uniform spans.
            let band_h = (group_y1 - group_y0).max(1);
            let band_w = (group_x1 - group_x0).max(1);
            let aspect_ok = band_w * 10 >= band_h * 35;
            if aspect_ok {
                let pad_y = (band_h / 2).max(first_h).max(14);
                let pad_x = (band_w / 14).max(20);
                let cx0 = group_x0.saturating_sub(pad_x);
                let cy0 = group_y0.saturating_sub(pad_y);
                let cx1 = (group_x1 + pad_x).min(w);
                let cy1 = (group_y1 + pad_y).min(h);
                let bx = ((cx0 as f64) * scale).floor() as u32;
                let by = ((cy0 as f64) * scale).floor() as u32;
                let bx1 = (((cx1 as f64) * scale).ceil() as u32).min(orig_w);
                let by1 = (((cy1 as f64) * scale).ceil() as u32).min(orig_h);
                if bx1 > bx + 40 && by1 > by + 20 {
                    // Slight preference for lower bands (typical passport layout)
                    // without disqualifying upper-half A4 scans.
                    let y_bonus = 100 + ((group_y1 * 25) / h.max(1)) as u64;
                    scored_bands.push((
                        group_score.saturating_mul(y_bonus),
                        CropBox {
                            x: bx,
                            y: by,
                            width: bx1 - bx,
                            height: by1 - by,
                        },
                    ));
                }
            }
        }
    }

    scored_bands.sort_by_key(|a| std::cmp::Reverse(a.0));

    let mut crops: Vec<CropBox> = Vec::new();
    for (_, candidate) in scored_bands {
        if crops
            .iter()
            .any(|existing| boxes_overlap_heavily(*existing, candidate))
        {
            continue;
        }
        crops.push(candidate);
        if crops.len() >= 2 {
            break;
        }
    }

    // Always include a bottom-strip fallback (bottom 40% of the image), which
    // covers full-frame passport photos AND TD1 ID cards (such as Ukrainian ID
    // cards whose 3-line MRZ occupies the lower ~40% of the back side).
    let bottom_y = (orig_h * 60) / 100;
    let bottom_crop = CropBox {
        x: 0,
        y: bottom_y,
        width: orig_w,
        height: orig_h - bottom_y,
    };
    if !crops
        .iter()
        .any(|existing| boxes_overlap_heavily(*existing, bottom_crop))
    {
        crops.push(bottom_crop);
    }

    // For portrait A4-like scans (H >= 1.25 * W), passports are very frequently
    // placed in the top half of the flatbed scanner (MRZ sits near y = 34%..64%).
    if orig_h * 100 >= orig_w * 125 && crops.len() < 3 {
        let mid_y = (orig_h * 34) / 100;
        let mid_h = (orig_h * 34) / 100;
        let mid_crop = CropBox {
            x: 0,
            y: mid_y,
            width: orig_w,
            height: mid_h.min(orig_h - mid_y),
        };
        if !crops
            .iter()
            .any(|existing| boxes_overlap_heavily(*existing, mid_crop))
        {
            crops.push(mid_crop);
        }
    }

    crops
}

fn boxes_overlap_heavily(a: CropBox, b: CropBox) -> bool {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.width).min(b.x + b.width);
    let y1 = (a.y + a.height).min(b.y + b.height);
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    let inter = u64::from(x1 - x0) * u64::from(y1 - y0);
    let min_area = (u64::from(a.width) * u64::from(a.height))
        .min(u64::from(b.width) * u64::from(b.height))
        .max(1);
    inter * 100 >= min_area * 65
}

/// Estimate fine tilt angle (-8..+8 degrees) of a cropped MRZ strip by
/// maximizing the variance of its horizontal ink projection.
pub(crate) fn estimate_strip_skew_deg(gray: &GrayImage) -> f32 {
    let w = gray.width();
    let h = gray.height();
    if w < 100 || h < 24 {
        return 0.0;
    }
    let small_w = w.min(500);
    let scale = f64::from(w) / f64::from(small_w);
    let small_h = ((f64::from(h) / scale).round() as u32).max(16);
    let small = if small_w < w {
        imageops::resize(gray, small_w, small_h, FilterType::Triangle)
    } else {
        gray.clone()
    };

    let sw = small.width() as i32;
    let sh = small.height() as i32;
    let raw = small.as_raw();
    // Pre-invert to ink intensity (0 = white background, 255 = black ink).
    let ink: Vec<u8> = raw.iter().map(|&p| 255u8.saturating_sub(p)).collect();

    let score_angle = |deg: f32| -> f64 {
        let rad = deg.to_radians();
        let cos = rad.cos();
        let sin = rad.sin();
        let cx = sw as f32 * 0.5;
        let cy = sh as f32 * 0.5;
        let mut row_sums = vec![0.0f64; sh as usize];
        // Sample every 2nd column for speed without losing angular precision.
        for y in 0..sh {
            let dy = y as f32 - cy;
            let mut sum = 0.0f64;
            let mut x = 0i32;
            while x < sw {
                let dx = x as f32 - cx;
                let sx = (cx + dx * cos - dy * sin).round() as i32;
                let sy = (cy + dx * sin + dy * cos).round() as i32;
                if sx >= 0 && sx < sw && sy >= 0 && sy < sh {
                    let v = ink[(sy * sw + sx) as usize];
                    if v > 24 {
                        sum += f64::from(v);
                    }
                }
                x += 2;
            }
            row_sums[y as usize] = sum;
        }
        let mean = row_sums.iter().sum::<f64>() / (row_sums.len().max(1) as f64);
        row_sums
            .iter()
            .map(|&v| {
                let d = v - mean;
                d * d
            })
            .sum()
    };

    let mut best_deg = 0.0f32;
    let mut best_score = score_angle(0.0);
    for coarse in [-8, -6, -4, -2, 2, 4, 6, 8] {
        let deg = coarse as f32;
        let score = score_angle(deg);
        if score > best_score {
            best_score = score;
            best_deg = deg;
        }
    }
    let center = best_deg;
    for step in [-3, -2, -1, 1, 2, 3] {
        let deg = (center + step as f32 * 0.5).clamp(-9.0, 9.0);
        let score = score_angle(deg);
        if score > best_score {
            best_score = score;
            best_deg = deg;
        }
    }
    best_deg
}

/// Rotate a grayscale strip by `deg` degrees (bilinear, white background).
pub(crate) fn rotate_small_angle(gray: &GrayImage, deg: f32) -> GrayImage {
    if deg.abs() < 0.4 {
        return gray.clone();
    }
    let w = gray.width() as i32;
    let h = gray.height() as i32;
    let rad = deg.to_radians();
    let cos = rad.cos();
    let sin = rad.sin();
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let src = gray.as_raw();
    let mut out = vec![255u8; (w * h) as usize];

    for y in 0..h {
        let dy = y as f32 - cy;
        let dst_row = (y * w) as usize;
        for x in 0..w {
            let dx = x as f32 - cx;
            // Inverse mapping: read from (cx + dx*cos - dy*sin, cy + dx*sin + dy*cos).
            let sx = cx + dx * cos - dy * sin;
            let sy = cy + dx * sin + dy * cos;
            let x0 = sx.floor() as i32;
            let y0 = sy.floor() as i32;
            if x0 >= 0 && x0 + 1 < w && y0 >= 0 && y0 + 1 < h {
                let fx = sx - x0 as f32;
                let fy = sy - y0 as f32;
                let idx00 = (y0 * w + x0) as usize;
                let p00 = f32::from(src[idx00]);
                let p10 = f32::from(src[idx00 + 1]);
                let p01 = f32::from(src[idx00 + w as usize]);
                let p11 = f32::from(src[idx00 + w as usize + 1]);
                let top = p00 + (p10 - p00) * fx;
                let bot = p01 + (p11 - p01) * fx;
                let val = (top + (bot - top) * fy).round().clamp(0.0, 255.0) as u8;
                out[dst_row + x as usize] = val;
            }
        }
    }
    GrayImage::from_raw(gray.width(), gray.height(), out).unwrap_or_else(|| gray.clone())
}

fn scale_and_pad_strip(gray: &GrayImage) -> GrayImage {
    let w = gray.width().max(1);
    let h = gray.height().max(1);
    let resized = if !(TARGET_STRIP_WIDTH..=MAX_STRIP_WIDTH).contains(&w) || h > MAX_STRIP_HEIGHT {
        let scale_w = f64::from(TARGET_STRIP_WIDTH) / f64::from(w);
        let max_scale_w = f64::from(MAX_STRIP_WIDTH) / f64::from(w);
        let max_scale_h = f64::from(MAX_STRIP_HEIGHT) / f64::from(h);
        let scale = scale_w.min(max_scale_w).min(max_scale_h).clamp(0.35, 3.0);
        let new_w = ((f64::from(w) * scale).round() as u32).clamp(1, MAX_STRIP_WIDTH);
        let new_h = ((f64::from(h) * scale).round() as u32).clamp(1, MAX_STRIP_HEIGHT);
        imageops::resize(gray, new_w, new_h, FilterType::CatmullRom)
    } else {
        gray.clone()
    };

    let pw = resized.width() + QUIET_BORDER_PX * 2;
    let ph = resized.height() + QUIET_BORDER_PX * 2;
    let mut padded = GrayImage::from_pixel(pw, ph, Luma([255u8]));
    imageops::replace(
        &mut padded,
        &resized,
        i64::from(QUIET_BORDER_PX),
        i64::from(QUIET_BORDER_PX),
    );
    padded
}

/// Crop, deskew, enhance, scale, and pad one MRZ strip candidate from an
/// already-oriented page image.
pub(crate) fn prepare_mrz_strip(
    luma: &GrayImage,
    ink_page: Option<&GrayImage>,
    crop: CropBox,
) -> PreparedStrip {
    let sub = imageops::crop_imm(luma, crop.x, crop.y, crop.width, crop.height).to_image();
    let flat_radius = ((sub.height() as usize) / 4).clamp(12, 42);
    let flat_raw = flatten_background(&sub, flat_radius);
    let ink_flat_opt = ink_page.map(|ink_img| {
        let ink_sub =
            imageops::crop_imm(ink_img, crop.x, crop.y, crop.width, crop.height).to_image();
        flatten_background(&ink_sub, flat_radius)
    });

    // Estimate tilt on the cleanest channel (ink-isolated when color, else flattened luma).
    let skew_source = ink_flat_opt.as_ref().unwrap_or(&flat_raw);
    let skew_deg = estimate_strip_skew_deg(skew_source);
    let deskewed_flat = rotate_small_angle(&flat_raw, skew_deg);
    let ink_deskewed_opt = ink_flat_opt
        .as_ref()
        .map(|ink_flat| rotate_small_angle(ink_flat, skew_deg));

    // Binarize the already contrast-stretched, guilloche-suppressed strip so
    // faint polycarbonate laser-engraved MRZ (contrast 10-15 gray levels) is
    // preserved cleanly instead of wiped out by a raw-pixel threshold.
    let bin_source = ink_deskewed_opt.as_ref().unwrap_or(&deskewed_flat);
    let bin_radius = ((bin_source.height() as usize) / 6).clamp(10, 32);
    let binarized = scale_and_pad_strip(&adaptive_threshold(bin_source, bin_radius, 30));
    let flattened = scale_and_pad_strip(&deskewed_flat);
    let ink_isolated = ink_deskewed_opt.as_ref().map(scale_and_pad_strip);

    PreparedStrip {
        flattened,
        binarized,
        ink_isolated,
    }
}

/// Prepare a clean upright grayscale full-page image for visual-zone OCR
/// (`issued_on` and `issuing_authority`), suppressing colored guilloche when
/// possible and normalizing uneven lighting.
pub(crate) fn prepare_visual_page(oriented: &DynamicImage) -> GrayImage {
    let base = ink_isolated_gray(oriented).unwrap_or_else(|| oriented.to_luma8());
    let radius = ((base.width().min(base.height()) as usize) / 18).clamp(18, 56);
    flatten_background(&base, radius)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    #[test]
    fn ink_isolation_erases_colored_guilloche_while_keeping_black_ink() {
        let mut rgb = RgbImage::from_pixel(120, 60, Rgb([245, 245, 245]));
        // Draw colored blue and pink guilloche bars (should vanish under max(R,G,B)).
        for y in 0..60 {
            for x in 0..60 {
                rgb.put_pixel(x, y, Rgb([70, 145, 230]));
            }
            for x in 60..120 {
                rgb.put_pixel(x, y, Rgb([232, 120, 140]));
            }
        }
        // Draw black MRZ stroke.
        for x in 10..110 {
            rgb.put_pixel(x, 30, Rgb([18, 22, 20]));
        }
        let dyn_img = DynamicImage::ImageRgb8(rgb);
        let isolated = ink_isolated_gray(&dyn_img).expect("color image should isolate ink");
        // Colored backgrounds become very bright (>= 230), black ink stays dark (22).
        assert!(isolated.get_pixel(5, 5)[0] >= 225);
        assert!(isolated.get_pixel(80, 5)[0] >= 225);
        assert!(isolated.get_pixel(50, 30)[0] <= 25);
    }

    #[test]
    fn locate_mrz_crops_finds_parallel_bars_even_in_upper_half_of_a4() {
        let mut img = GrayImage::from_pixel(1000, 1400, Luma([245u8]));
        // Synthetic two-line MRZ sitting in the upper half of an A4 scan (y = 520..585).
        for line_y in [525u32, 560u32] {
            for col in 0..44u32 {
                let x0 = 120 + col * 17;
                for dy in 0..18u32 {
                    for dx in 0..10u32 {
                        img.put_pixel(x0 + dx, line_y + dy, Luma([20u8]));
                    }
                }
            }
        }
        let crops = locate_mrz_crops(&img);
        assert!(!crops.is_empty());
        let found_upper = crops
            .iter()
            .any(|c| c.y <= 525 && c.y + c.height >= 578 && c.width >= 600);
        assert!(found_upper, "expected upper-half MRZ band in {crops:?}");
    }

    #[test]
    fn estimate_strip_skew_detects_tilted_lines() {
        let mut base = GrayImage::from_pixel(600, 140, Luma([250u8]));
        for line_y in [45u32, 85u32] {
            for col in 0..40u32 {
                let x0 = 40 + col * 13;
                for dy in 0..14u32 {
                    for dx in 0..8u32 {
                        base.put_pixel(x0 + dx, line_y + dy, Luma([15u8]));
                    }
                }
            }
        }
        let tilted = rotate_small_angle(&base, 4.0);
        let detected = estimate_strip_skew_deg(&tilted);
        // Rotating back by `detected` cancels the +4.0 tilt (so detected ≈ -4.0).
        assert!(
            (detected + 4.0).abs() <= 1.25,
            "expected ~ -4.0 deg, got {detected}"
        );
    }

    #[test]
    fn exif_orientation_parser_reads_valid_tag_and_ignores_garbage() {
        assert_eq!(read_jpeg_exif_orientation(b"not a jpeg"), None);
        // Minimal JPEG SOI + APP1 Exif (little-endian TIFF) with Orientation = 6 (90 CW).
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        let mut payload = b"Exif\0\0".to_vec();
        payload.extend_from_slice(b"II"); // little endian
        payload.extend_from_slice(&42u16.to_le_bytes());
        payload.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset
        payload.extend_from_slice(&1u16.to_le_bytes()); // 1 entry
        payload.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation tag
        payload.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        payload.extend_from_slice(&1u32.to_le_bytes()); // count
        payload.extend_from_slice(&6u16.to_le_bytes()); // value = 6
        payload.extend_from_slice(&0u16.to_le_bytes());
        let len = (payload.len() + 2) as u16;
        jpeg.extend_from_slice(&len.to_be_bytes());
        jpeg.extend_from_slice(&payload);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        assert_eq!(read_jpeg_exif_orientation(&jpeg), Some(6));
    }

    #[test]
    fn faint_polycarbonate_laser_mrz_is_localized_and_preserved_after_binarization() {
        // Simulates a low-contrast Ukrainian polycarbonate laser-engraved MRZ:
        // background ~195, laser strokes ~183 (only 12 gray levels of raw contrast).
        let mut img = GrayImage::from_pixel(1000, 700, Luma([195u8]));
        for line_y in [540u32, 590u32] {
            for col in 0..44u32 {
                let x0 = 80 + col * 19;
                for dy in 0..22u32 {
                    for dx in 0..11u32 {
                        img.put_pixel(x0 + dx, line_y + dy, Luma([183u8]));
                    }
                }
            }
        }
        let crops = locate_mrz_crops(&img);
        assert!(
            crops
                .iter()
                .any(|c| c.y <= 540 && c.y + c.height >= 612 && c.width >= 700),
            "expected faint polycarbonate MRZ band in {crops:?}"
        );
        let strip = prepare_mrz_strip(&img, None, crops[0]);
        let dark_pixels = strip
            .binarized
            .as_raw()
            .iter()
            .filter(|&&p| p < 128)
            .count();
        assert!(
            dark_pixels > 5_000,
            "faint polycarbonate MRZ should survive adaptive binarization (got {dark_pixels} dark px)"
        );
    }
}
