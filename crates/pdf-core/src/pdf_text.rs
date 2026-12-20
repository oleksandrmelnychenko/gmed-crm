use std::collections::BTreeMap;
use std::sync::OnceLock;

use printpdf::{
    DictItem, FontMetrics, Op, ParsedFont, PdfDocument, PdfFontHandle, PdfSaveOptions, TextItem,
};

const PDF_ARIAL_REGULAR_BYTES: &[u8] = include_bytes!("../../../docs/comparison/fonts/arial.ttf");
const PDF_ARIAL_BOLD_BYTES: &[u8] = include_bytes!("../../../docs/comparison/fonts/arialbd.ttf");
const PDF_ONEST_REGULAR_BYTES: &[u8] =
    include_bytes!("../../../docs/comparison/fonts/Onest-Regular.ttf");
const PDF_ONEST_SEMIBOLD_BYTES: &[u8] =
    include_bytes!("../../../docs/comparison/fonts/Onest-SemiBold.ttf");
const PT_TO_MM: f32 = 25.4 / 72.0;

pub fn unicode_pdf_font_face(bold: bool) -> Result<ttf_parser::Face<'static>, &'static str> {
    ttf_parser::Face::parse(
        if bold {
            PDF_ARIAL_BOLD_BYTES
        } else {
            PDF_ARIAL_REGULAR_BYTES
        },
        0,
    )
    .map_err(|_| "Failed to load PDF font metrics")
}

fn cached_arial_face(bold: bool) -> &'static ttf_parser::Face<'static> {
    static REGULAR: OnceLock<ttf_parser::Face<'static>> = OnceLock::new();
    static BOLD: OnceLock<ttf_parser::Face<'static>> = OnceLock::new();
    if bold {
        BOLD.get_or_init(|| {
            ttf_parser::Face::parse(PDF_ARIAL_BOLD_BYTES, 0)
                .expect("bundled Arial Bold font must parse")
        })
    } else {
        REGULAR.get_or_init(|| {
            ttf_parser::Face::parse(PDF_ARIAL_REGULAR_BYTES, 0)
                .expect("bundled Arial Regular font must parse")
        })
    }
}

fn cached_onest_face(bold: bool) -> &'static ttf_parser::Face<'static> {
    static REGULAR: OnceLock<ttf_parser::Face<'static>> = OnceLock::new();
    static SEMIBOLD: OnceLock<ttf_parser::Face<'static>> = OnceLock::new();
    if bold {
        SEMIBOLD.get_or_init(|| {
            ttf_parser::Face::parse(PDF_ONEST_SEMIBOLD_BYTES, 0)
                .expect("bundled Onest SemiBold font must parse")
        })
    } else {
        REGULAR.get_or_init(|| {
            ttf_parser::Face::parse(PDF_ONEST_REGULAR_BYTES, 0)
                .expect("bundled Onest Regular font must parse")
        })
    }
}

/// The face a text is set in and, for Onest, the Arial face that draws the
/// characters Onest has no glyph for (µ, Greek letters, superscript digits).
#[derive(Clone, Copy)]
struct Faces {
    primary: &'static ttf_parser::Face<'static>,
    fallback: Option<&'static ttf_parser::Face<'static>>,
}

impl Faces {
    fn arial(bold: bool) -> Self {
        Self {
            primary: cached_arial_face(bold),
            fallback: None,
        }
    }

    fn onest(bold: bool) -> Self {
        Self {
            primary: cached_onest_face(bold),
            fallback: Some(cached_arial_face(bold)),
        }
    }
}

fn face_advance_em(face: &ttf_parser::Face<'static>, character: char) -> Option<f32> {
    let glyph = face.glyph_index(character)?;
    let advance = face.glyph_hor_advance(glyph)?;
    Some(f32::from(advance) / face.units_per_em().max(1) as f32)
}

fn face_text_width_mm(face: Faces, text: &str, size_pt: f32) -> f32 {
    let em: f32 = text
        .chars()
        .map(|character| {
            face_advance_em(face.primary, character)
                .or_else(|| {
                    face.fallback
                        .and_then(|fallback| face_advance_em(fallback, character))
                })
                .unwrap_or(0.5)
        })
        .sum();
    em * size_pt * PT_TO_MM
}

/// True when Onest cannot draw the character but the bundled Arial can.
fn needs_onest_fallback(character: char, bold: bool) -> bool {
    cached_onest_face(bold).glyph_index(character).is_none()
        && cached_arial_face(bold).glyph_index(character).is_some()
}

/// A subscript or superscript digit or sign that neither font can draw is
/// printed as the plain character instead of an empty box ("HbA₁c" as "HbA1c").
fn drawable_character(character: char, bold: bool) -> char {
    if cached_onest_face(bold).glyph_index(character).is_some()
        || cached_arial_face(bold).glyph_index(character).is_some()
    {
        return character;
    }
    match character {
        '\u{2080}'..='\u{2089}' => {
            char::from_u32('0' as u32 + (character as u32 - 0x2080)).unwrap_or(character)
        }
        '\u{2070}' | '\u{2074}'..='\u{2079}' => {
            char::from_u32('0' as u32 + (character as u32 - 0x2070)).unwrap_or(character)
        }
        '\u{207A}' | '\u{208A}' => '+',
        '\u{207B}' | '\u{208B}' | '\u{2212}' => '-',
        _ => character,
    }
}

/// Draws the characters Onest has no glyph for in Arial of the same weight
/// and size. Without this they are missing from the PDF ("Tsd./µl" printed
/// as "Tsd./ l"). Arial is embedded only in a document that needs it.
pub fn apply_onest_glyph_fallback(
    document: &mut PdfDocument,
    pages: &mut [printpdf::PdfPage],
    onest_regular: &PdfFontHandle,
    onest_bold: &PdfFontHandle,
) -> Result<(), &'static str> {
    let mut arial: [Option<PdfFontHandle>; 2] = [None, None];
    for page in pages {
        let mut current: Option<(bool, printpdf::Pt)> = None;
        let mut ops = Vec::with_capacity(page.ops.len());
        for op in std::mem::take(&mut page.ops) {
            if let Op::SetFont { font, size } = &op {
                current = if font == onest_regular {
                    Some((false, *size))
                } else if font == onest_bold {
                    Some((true, *size))
                } else {
                    None
                };
            }
            let split = match (&op, current) {
                (Op::ShowText { items }, Some((bold, size))) => match items.as_slice() {
                    [TextItem::Text(text)]
                        if text.chars().any(|ch| {
                            needs_onest_fallback(ch, bold) || drawable_character(ch, bold) != ch
                        }) =>
                    {
                        Some((text.clone(), bold, size))
                    }
                    _ => None,
                },
                _ => None,
            };
            let Some((text, bold, size)) = split else {
                ops.push(op);
                continue;
            };
            let slot = usize::from(bold);
            if arial[slot].is_none() {
                let (bytes, name) = if bold {
                    (PDF_ARIAL_BOLD_BYTES, "Arial Bold")
                } else {
                    (PDF_ARIAL_REGULAR_BYTES, "Arial")
                };
                let font = parsed_unicode_pdf_font(bytes, name)
                    .ok_or("Failed to load PDF fallback font")?;
                arial[slot] = Some(PdfFontHandle::External(document.add_font(&font)));
            }
            let fallback_font = arial[slot]
                .clone()
                .ok_or("Failed to load PDF fallback font")?;
            let onest_font = if bold { onest_bold } else { onest_regular };
            let mut run = String::new();
            let mut run_is_fallback = false;
            let flush = |run: &mut String, fallback: bool, ops: &mut Vec<Op>| {
                if run.is_empty() {
                    return;
                }
                let text = std::mem::take(run);
                if fallback {
                    ops.push(Op::SetFont {
                        font: fallback_font.clone(),
                        size,
                    });
                    ops.push(unicode_show_text_op(&text));
                    ops.push(Op::SetFont {
                        font: onest_font.clone(),
                        size,
                    });
                } else {
                    ops.push(unicode_show_text_op(&text));
                }
            };
            for character in text.chars() {
                let character = drawable_character(character, bold);
                let fallback = needs_onest_fallback(character, bold);
                if fallback != run_is_fallback {
                    flush(&mut run, run_is_fallback, &mut ops);
                    run_is_fallback = fallback;
                }
                run.push(character);
            }
            flush(&mut run, run_is_fallback, &mut ops);
        }
        page.ops = ops;
    }
    Ok(())
}

fn face_cap_height_mm(face: &ttf_parser::Face<'static>, size_pt: f32) -> f32 {
    let upem = face.units_per_em().max(1) as f32;
    let cap_units = face.capital_height().map(f32::from).unwrap_or(upem * 0.716);
    (cap_units / upem) * size_pt * PT_TO_MM
}

fn face_descender_mm(face: &ttf_parser::Face<'static>, size_pt: f32) -> f32 {
    let upem = face.units_per_em().max(1) as f32;
    let desc_units = (-face.descender()).max(0) as f32;
    (desc_units / upem) * size_pt * PT_TO_MM
}

fn wrap_face_text(face: Faces, text: &str, size_pt: f32, max_width_mm: f32) -> Vec<String> {
    let normalized = text.trim();
    if normalized.is_empty() {
        return Vec::new();
    }
    let limit_mm = max_width_mm.max(2.0);
    let mut lines = Vec::new();

    for paragraph in normalized.lines() {
        let paragraph = paragraph.trim();
        if paragraph.is_empty() {
            continue;
        }
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if face_text_width_mm(face, &candidate, size_pt) <= limit_mm {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if face_text_width_mm(face, word, size_pt) <= limit_mm {
                current.push_str(word);
                continue;
            }
            for ch in word.chars() {
                let mut next = current.clone();
                next.push(ch);
                if !current.is_empty() && face_text_width_mm(face, &next, size_pt) > limit_mm {
                    lines.push(std::mem::take(&mut current));
                }
                current.push(ch);
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }

    lines
}

fn wrap_face_chars(face: Faces, text: &str, size_pt: f32, max_width_mm: f32) -> Vec<String> {
    let limit_mm = max_width_mm.max(4.0);
    let mut lines = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        let mut candidate = current.clone();
        candidate.push(ch);
        if !current.is_empty() && face_text_width_mm(face, &candidate, size_pt) > limit_mm {
            lines.push(std::mem::take(&mut current));
        }
        current.push(ch);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn truncate_face_text_mm(face: Faces, text: &str, size_pt: f32, max_width_mm: f32) -> String {
    if face_text_width_mm(face, text, size_pt) <= max_width_mm {
        return text.to_string();
    }
    let ellipsis = "…";
    let ellipsis_mm = face_text_width_mm(face, ellipsis, size_pt);
    let budget_mm = (max_width_mm - ellipsis_mm).max(0.0);
    let mut out = String::new();
    for ch in text.chars() {
        let mut next = out.clone();
        next.push(ch);
        if face_text_width_mm(face, &next, size_pt) > budget_mm {
            break;
        }
        out = next;
    }
    out.push('…');
    out
}

/// Exact horizontal advance width of `text` in millimetres using the bundled
/// Arial Regular or Arial Bold TrueType glyph metrics.
pub fn unicode_text_width_mm(text: &str, size_pt: f32, bold: bool) -> f32 {
    face_text_width_mm(Faces::arial(bold), text, size_pt)
}

/// Capital letter height above the baseline in millimetres for the bundled Arial face.
pub fn unicode_cap_height_mm(size_pt: f32, bold: bool) -> f32 {
    face_cap_height_mm(cached_arial_face(bold), size_pt)
}

/// Descender depth below the baseline in millimetres (positive value) for the bundled Arial face.
pub fn unicode_descender_mm(size_pt: f32, bold: bool) -> f32 {
    face_descender_mm(cached_arial_face(bold), size_pt)
}

/// Wraps `text` cleanly into lines that fit `max_width_mm` using exact Arial
/// Regular or Bold glyph advances. Explicit newlines start a new wrapped line.
pub fn wrap_unicode_text(text: &str, size_pt: f32, max_width_mm: f32, bold: bool) -> Vec<String> {
    wrap_face_text(Faces::arial(bold), text, size_pt, max_width_mm)
}

/// Truncates `text` with `…` only when its exact Arial width exceeds `max_width_mm`.
pub fn truncate_unicode_text_mm(text: &str, size_pt: f32, max_width_mm: f32, bold: bool) -> String {
    truncate_face_text_mm(Faces::arial(bold), text, size_pt, max_width_mm)
}

/// Exact horizontal advance width of `text` in millimetres using the bundled
/// Onest Regular or Onest SemiBold TrueType glyph metrics.
pub fn onest_text_width_mm(text: &str, size_pt: f32, bold: bool) -> f32 {
    face_text_width_mm(Faces::onest(bold), text, size_pt)
}

pub fn onest_cap_height_mm(size_pt: f32, bold: bool) -> f32 {
    face_cap_height_mm(cached_onest_face(bold), size_pt)
}

pub fn onest_descender_mm(size_pt: f32, bold: bool) -> f32 {
    face_descender_mm(cached_onest_face(bold), size_pt)
}

pub fn wrap_onest_text(text: &str, size_pt: f32, max_width_mm: f32, bold: bool) -> Vec<String> {
    wrap_face_text(Faces::onest(bold), text, size_pt, max_width_mm)
}

pub fn wrap_onest_chars(text: &str, size_pt: f32, max_width_mm: f32, bold: bool) -> Vec<String> {
    wrap_face_chars(Faces::onest(bold), text, size_pt, max_width_mm)
}

pub fn truncate_onest_text_mm(text: &str, size_pt: f32, max_width_mm: f32, bold: bool) -> String {
    truncate_face_text_mm(Faces::onest(bold), text, size_pt, max_width_mm)
}

pub fn pdf_text_save_options() -> PdfSaveOptions {
    // Some legacy builders emit pre-encoded Tj operations for built-in fonts;
    // Unicode builders use embedded fonts and regular ShowText operations.
    PdfSaveOptions {
        secure: false,
        ..Default::default()
    }
}

pub fn win_ansi_show_text_op(text: &str) -> Op {
    let data = encode_win_ansi_text(text);
    Op::Unknown {
        key: "Tj".to_string(),
        value: vec![DictItem::String {
            literal: !needs_hex_encoding(&data),
            data,
        }],
    }
}

pub fn unicode_show_text_op(text: &str) -> Op {
    Op::ShowText {
        items: vec![TextItem::Text(text.to_string())],
    }
}

pub fn add_unicode_pdf_fonts(
    document: &mut PdfDocument,
) -> Result<(PdfFontHandle, PdfFontHandle), &'static str> {
    let regular_font = parsed_unicode_pdf_font(PDF_ARIAL_REGULAR_BYTES, "Arial")
        .ok_or("Failed to load PDF regular font")?;
    let bold_font = parsed_unicode_pdf_font(PDF_ARIAL_BOLD_BYTES, "Arial Bold")
        .ok_or("Failed to load PDF bold font")?;
    let regular = PdfFontHandle::External(document.add_font(&regular_font));
    let bold = PdfFontHandle::External(document.add_font(&bold_font));
    Ok((regular, bold))
}

/// Embeds GMED's brand Onest Regular and SemiBold TrueType fonts for invoice
/// and correction PDFs (Munich DIN 5008 style).
pub fn add_onest_pdf_fonts(
    document: &mut PdfDocument,
) -> Result<(PdfFontHandle, PdfFontHandle), &'static str> {
    let regular_font = parsed_unicode_pdf_font(PDF_ONEST_REGULAR_BYTES, "Onest")
        .ok_or("Failed to load Onest Regular PDF font")?;
    let bold_font = parsed_unicode_pdf_font(PDF_ONEST_SEMIBOLD_BYTES, "Onest SemiBold")
        .ok_or("Failed to load Onest SemiBold PDF font")?;
    let regular = PdfFontHandle::External(document.add_font(&regular_font));
    let bold = PdfFontHandle::External(document.add_font(&bold_font));
    Ok((regular, bold))
}

fn parsed_unicode_pdf_font(bytes: &[u8], font_name: &str) -> Option<ParsedFont> {
    let face = ttf_parser::Face::parse(bytes, 0).ok()?;
    let cmap = face.tables().cmap?;
    let mut codepoint_to_glyph = BTreeMap::new();
    let mut glyph_widths = BTreeMap::new();

    for subtable in cmap.subtables {
        if !subtable.is_unicode() {
            continue;
        }
        subtable.codepoints(|codepoint| {
            let Some(character) = char::from_u32(codepoint) else {
                return;
            };
            let Some(glyph) = face.glyph_index(character) else {
                return;
            };
            codepoint_to_glyph.entry(codepoint).or_insert(glyph.0);
            glyph_widths.entry(glyph.0).or_insert_with(|| {
                face.glyph_hor_advance(glyph)
                    .unwrap_or(face.units_per_em() / 2)
            });
        });
    }

    Some(ParsedFont::with_glyph_data(
        bytes.to_vec(),
        0,
        Some(font_name.to_string()),
        codepoint_to_glyph,
        glyph_widths,
        face.units_per_em(),
        FontMetrics {
            ascent: face.ascender(),
            descent: face.descender(),
        },
    ))
}

fn needs_hex_encoding(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .any(|&byte| !(32..=126).contains(&byte) || matches!(byte, b'(' | b')' | b'\\' | b'%'))
}

fn encode_win_ansi_text(text: &str) -> Vec<u8> {
    text.chars().map(win_ansi_byte).collect()
}

fn win_ansi_byte(ch: char) -> u8 {
    match ch {
        '\t' | '\n' | '\r' => b' ',
        '\u{20AC}' => 0x80,
        '\u{201A}' => 0x82,
        '\u{0192}' => 0x83,
        '\u{201E}' => 0x84,
        '\u{2026}' => 0x85,
        '\u{2020}' => 0x86,
        '\u{2021}' => 0x87,
        '\u{02C6}' => 0x88,
        '\u{2030}' => 0x89,
        '\u{0160}' => 0x8A,
        '\u{2039}' => 0x8B,
        '\u{0152}' => 0x8C,
        '\u{017D}' => 0x8E,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201C}' => 0x93,
        '\u{201D}' => 0x94,
        '\u{2022}' => 0x95,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{02DC}' => 0x98,
        '\u{2122}' => 0x99,
        '\u{0161}' => 0x9A,
        '\u{203A}' => 0x9B,
        '\u{0153}' => 0x9C,
        '\u{017E}' => 0x9E,
        '\u{0178}' => 0x9F,
        ' '..='~' | '\u{00A0}'..='\u{00FF}' => ch as u32 as u8,
        _ => b'?',
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PDF_ARIAL_BOLD_BYTES, PDF_ARIAL_REGULAR_BYTES, encode_win_ansi_text,
        parsed_unicode_pdf_font,
    };

    #[test]
    fn win_ansi_encoder_supports_german_text() {
        assert_eq!(
            encode_win_ansi_text("Müller Köln Straße Ärzteteam €"),
            b"M\xFCller K\xF6ln Stra\xDFe \xC4rzteteam \x80"
        );
    }

    #[test]
    fn bundled_arial_and_onest_fonts_include_cyrillic_and_german_glyphs() {
        for (bytes, name) in [
            (PDF_ARIAL_REGULAR_BYTES, "Arial"),
            (PDF_ARIAL_BOLD_BYTES, "Arial Bold"),
            (super::PDF_ONEST_REGULAR_BYTES, "Onest"),
            (super::PDF_ONEST_SEMIBOLD_BYTES, "Onest SemiBold"),
        ] {
            let font = parsed_unicode_pdf_font(bytes, name).expect("bundled font should parse");
            for ch in ['Ж', 'ї', 'є', 'і', 'ґ', 'ä', 'ö', 'ü', 'ß', '€', '§'] {
                assert!(
                    font.codepoint_to_glyph.contains_key(&(ch as u32)),
                    "{name} missing glyph {ch:?}"
                );
            }
        }
    }

    #[test]
    fn arial_glyph_metrics_wrap_narrow_headers_and_distinguish_bold() {
        let regular_mm = super::unicode_text_width_mm("Gesamtbetrag 145,00 €", 9.3, false);
        let bold_mm = super::unicode_text_width_mm("Gesamtbetrag 145,00 €", 9.3, true);
        assert!(
            bold_mm > regular_mm,
            "bold ({bold_mm}) should be wider than regular ({regular_mm})"
        );
        assert!(super::unicode_text_width_mm("145,00 €", 9.3, false) > 10.0);

        // A narrow column (16 mm usable width) must wrap uppercase headers cleanly
        // instead of overflowing under a hardcoded minimum character floor.
        let wrapped = super::wrap_unicode_text("EINZELPREIS NETTO", 7.2, 16.0, true);
        assert!(wrapped.len() >= 2, "expected wrapped header: {wrapped:?}");
        for line in &wrapped {
            assert!(
                super::unicode_text_width_mm(line, 7.2, true) <= 16.05,
                "wrapped line {line:?} exceeded 16 mm"
            );
        }
    }
}
