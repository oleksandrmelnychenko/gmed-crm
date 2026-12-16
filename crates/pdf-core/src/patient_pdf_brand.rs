//! GMED letterhead, typography and graphite palette for generated PDFs.

use printpdf::{Color, Mm, Op, PaintMode, PdfFontHandle, Point, Pt, Rect, Rgb, WindingOrder};

use crate::pdf_text::{
    onest_text_width_mm, truncate_onest_text_mm, truncate_unicode_text_mm, unicode_show_text_op,
    unicode_text_width_mm, wrap_onest_text, wrap_unicode_text,
};

const FOOTER_FONT_SIZE_PT: f32 = 6.3;

#[derive(Clone, Debug, Default)]
pub struct PatientPdfBrand {
    pub name: String,
    pub responsible_person: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub website: Option<String>,
}

fn normalized_responsible_person(value: &str) -> &str {
    let value = value.trim();
    value
        .strip_prefix("c/o")
        .or_else(|| value.strip_prefix("C/O"))
        .unwrap_or(value)
        .trim_start_matches(|character: char| {
            character.is_whitespace() || matches!(character, '-' | '/' | ':' | '·')
        })
}

/// Joins a multi-line address into one footer line. Settings loaders decode the
/// JSONB string (`#>> '{}'`), so only real line breaks need handling here.
fn normalize_single_line(value: &str) -> String {
    value
        .replace('\r', "\n")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" — ")
}

fn website_display(value: &str) -> &str {
    value
        .trim()
        .strip_prefix("https://")
        .or_else(|| value.trim().strip_prefix("http://"))
        .unwrap_or(value.trim())
        .trim_end_matches('/')
}

impl PatientPdfBrand {
    fn identity_line(&self) -> String {
        let name = self.name.trim();
        let person = normalized_responsible_person(&self.responsible_person);
        if person.is_empty() || name.to_lowercase().contains(&person.to_lowercase()) {
            name.to_string()
        } else {
            format!("{name} {person}")
        }
    }

    fn footer_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let identity = self.identity_line();
        if !identity.is_empty() {
            lines.push(identity);
        }
        if let Some(address) = self.address.as_deref() {
            let address = normalize_single_line(address);
            if !address.is_empty() {
                lines.push(address);
            }
        }
        let mut contacts = Vec::new();
        if let Some(phone) = self
            .phone
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            contacts.push(format!("Tel.: {phone}"));
        }
        if let Some(email) = self
            .email
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            contacts.push(format!("E-Mail: {email}"));
        }
        if let Some(website) = self
            .website
            .as_deref()
            .map(website_display)
            .filter(|v| !v.is_empty())
        {
            contacts.push(format!("Web: {website}"));
        }
        if !contacts.is_empty() {
            lines.push(contacts.join(" · "));
        }
        lines
    }
}

fn rgb(r: f32, g: f32, b: f32) -> Color {
    Color::Rgb(Rgb::new(r, g, b, None))
}

fn rect(ops: &mut Vec<Op>, x: f32, y: f32, width: f32, height: f32, color: Color) {
    ops.push(Op::SetFillColor { col: color });
    ops.push(Op::DrawPolygon {
        polygon: Rect {
            x: Mm(x).into(),
            y: Mm(y).into(),
            width: Mm(width).into(),
            height: Mm(height).into(),
            mode: Some(PaintMode::Fill),
            winding_order: Some(WindingOrder::NonZero),
        }
        .to_polygon(),
    });
}

fn text(ops: &mut Vec<Op>, font: &PdfFontHandle, x: f32, y: f32, value: &str) {
    draw_text(
        ops,
        font,
        x,
        y,
        value,
        FOOTER_FONT_SIZE_PT,
        rgb(0.38, 0.39, 0.41),
    );
}

fn draw_text(
    ops: &mut Vec<Op>,
    font: &PdfFontHandle,
    x: f32,
    y: f32,
    value: &str,
    size: f32,
    col: Color,
) {
    if value.is_empty() {
        return;
    }
    ops.extend([
        Op::StartTextSection,
        Op::SetFont {
            font: font.clone(),
            size: Pt(size),
        },
        Op::SetTextCursor {
            pos: Point::new(Mm(x), Mm(y)),
        },
        Op::SetFillColor { col },
        unicode_show_text_op(value),
        Op::EndTextSection,
    ]);
}

fn measure_footer_width_mm(value: &str, use_onest: bool) -> f32 {
    if use_onest {
        onest_text_width_mm(value, FOOTER_FONT_SIZE_PT, false)
    } else {
        unicode_text_width_mm(value, FOOTER_FONT_SIZE_PT, false)
    }
}

fn wrap_footer_words(value: &str, max_width_mm: f32, use_onest: bool) -> Vec<String> {
    if use_onest {
        wrap_onest_text(value, FOOTER_FONT_SIZE_PT, max_width_mm, false)
    } else {
        wrap_unicode_text(value, FOOTER_FONT_SIZE_PT, max_width_mm, false)
    }
}

fn truncate_footer_mm(value: &str, max_width_mm: f32, use_onest: bool) -> String {
    if use_onest {
        truncate_onest_text_mm(value, FOOTER_FONT_SIZE_PT, max_width_mm, false)
    } else {
        truncate_unicode_text_mm(value, FOOTER_FONT_SIZE_PT, max_width_mm, false)
    }
}

/// Breaks a « · »-joined footer line into lines that fit `max_width_mm` using
/// real TrueType glyph metrics, keeping « · » separators intact when splitting
/// fails or falls back to word wrapping so mandatory details are never cut off.
fn split_at_separators(line: &str, max_width_mm: f32, use_onest: bool) -> Vec<String> {
    if measure_footer_width_mm(line, use_onest) <= max_width_mm {
        return vec![line.to_string()];
    }
    let mut lines: Vec<String> = Vec::new();
    for part in line.split(" · ") {
        match lines.last_mut() {
            Some(current)
                if measure_footer_width_mm(&format!("{current} · {part}"), use_onest)
                    <= max_width_mm =>
            {
                current.push_str(" · ");
                current.push_str(part);
            }
            _ => lines.push(part.to_string()),
        }
    }
    lines
}

/// Wraps a right-column footer line (e.g. bank details or tax numbers) to fit
/// `max_width_mm` without dropping characters: splits cleanly at ` · `
/// boundaries without leaving a dangling middot at the start of wrapped lines.
fn wrap_side_footer_line(line: &str, max_width_mm: f32, use_onest: bool) -> Vec<String> {
    if measure_footer_width_mm(line, use_onest) <= max_width_mm {
        return vec![line.to_string()];
    }
    let parts = line.split(" · ").collect::<Vec<_>>();
    if parts.len() > 1 {
        let mut lines: Vec<String> = Vec::new();
        for part in parts {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            match lines.last_mut() {
                Some(current)
                    if measure_footer_width_mm(&format!("{current} · {trimmed}"), use_onest)
                        <= max_width_mm =>
                {
                    current.push_str(" · ");
                    current.push_str(trimmed);
                }
                _ => {
                    if measure_footer_width_mm(trimmed, use_onest) <= max_width_mm {
                        lines.push(trimmed.to_string());
                    } else {
                        lines.extend(wrap_footer_words(trimmed, max_width_mm, use_onest));
                    }
                }
            }
        }
        return lines;
    }
    wrap_footer_words(line, max_width_mm, use_onest)
}

pub fn ink() -> Color {
    rgb(0.08, 0.09, 0.10)
}
pub fn graphite() -> Color {
    rgb(0.28, 0.31, 0.36)
}
pub fn muted() -> Color {
    rgb(0.41, 0.44, 0.48)
}
pub fn paper_tint() -> Color {
    rgb(0.966, 0.971, 0.978)
}
pub fn hairline() -> Color {
    rgb(0.88, 0.89, 0.91)
}

/// Coordinates in millimetres from the bottom left. Body margins remain
/// template-specific to preserve signature fields and physical print areas.
#[derive(Clone, Copy)]
pub struct Letterhead {
    pub left: f32,
    pub right: f32,
    pub header_rule: f32,
    pub footer_rule: f32,
    pub footer_top: f32,
}

impl Letterhead {
    /// The identifier belongs on the first page only. Continuations
    /// retain the branding and the total, without repeating patient data.
    pub(crate) fn report_pages(
        &self,
        pages: &mut [printpdf::PdfPage],
        regular: &PdfFontHandle,
        bold: &PdfFontHandle,
        brand: &PatientPdfBrand,
        reference: &str,
        page_label: &str,
    ) {
        let count = pages.len();
        let footer = brand.footer_lines();
        for (index, page) in pages.iter_mut().enumerate() {
            self.header(&mut page.ops, bold, if index == 0 { reference } else { "" });
            self.footer(&mut page.ops, regular, &footer);
            self.page_number(
                &mut page.ops,
                regular,
                &format!("{page_label} {} / {count}", index + 1),
            );
        }
    }

    pub fn header(&self, ops: &mut Vec<Op>, bold: &PdfFontHandle, reference: &str) {
        ops.extend(gmed_shared::pdf_logo::gmed_logo_ops(
            self.left,
            self.header_rule + 10.0,
            7.0,
            rgb(0.05, 0.06, 0.07),
        ));
        rect(
            ops,
            self.left,
            self.header_rule,
            self.right - self.left,
            0.22,
            header_rule_color(),
        );
        let available =
            self.right - self.left - 7.0 * gmed_shared::pdf_logo::GMED_LOGO_ASPECT - 5.0;
        let width = onest_text_width_mm(reference, 8.2, true);
        let size = 8.2 * (available / width.max(1.0)).min(1.0);
        draw_text(
            ops,
            bold,
            self.right - onest_text_width_mm(reference, size, true),
            self.header_rule + 3.5,
            reference,
            size,
            ink(),
        );
    }

    pub fn page_number(&self, ops: &mut Vec<Op>, regular: &PdfFontHandle, label: &str) {
        draw_text(
            ops,
            regular,
            self.right - onest_text_width_mm(label, 7.0, false),
            self.header_rule + 8.0,
            label,
            7.0,
            muted(),
        );
    }

    pub fn footer(&self, ops: &mut Vec<Op>, regular: &PdfFontHandle, lines: &[String]) {
        append_footer_lines(
            ops,
            lines,
            regular,
            self.left,
            self.right,
            self.footer_rule,
            self.footer_top,
            true,
        );
    }
}

pub const A4_LETTERHEAD: Letterhead = Letterhead {
    left: 18.0,
    right: 192.0,
    header_rule: 274.5,
    footer_rule: 21.5,
    footer_top: 18.8,
};

pub const LANDSCAPE_REPORT: Letterhead = Letterhead {
    left: 14.0,
    right: 283.0,
    header_rule: 194.5,
    footer_rule: 17.0,
    footer_top: 14.0,
};

fn header_rule_color() -> Color {
    rgb(0.84, 0.86, 0.88)
}
fn footer_rule_color() -> Color {
    rgb(0.80, 0.82, 0.85)
}

/// Subtle DIN 5008 B fold marks (105 mm / 210 mm from top) and center punch mark
/// (148.5 mm) along the outer left margin of an A4 letter sheet.
pub fn append_din5008_fold_marks(ops: &mut Vec<Op>) {
    let fold_color = rgb(0.79, 0.81, 0.84);
    let punch_color = rgb(0.64, 0.67, 0.71);
    rect(ops, 4.5, 297.0 - 105.0, 3.8, 0.2, fold_color.clone());
    rect(ops, 4.5, 297.0 - 148.5, 5.2, 0.2, punch_color);
    rect(ops, 4.5, 297.0 - 210.0, 3.8, 0.2, fold_color);
}

#[allow(clippy::too_many_arguments)]
pub fn append_company_chrome(
    ops: &mut Vec<Op>,
    brand: &PatientPdfBrand,
    font: &PdfFontHandle,
    left_mm: f32,
    right_mm: f32,
    header_rule_y_mm: f32,
    footer_rule_y_mm: f32,
    footer_content_top_mm: f32,
) {
    append_company_chrome_inner(
        ops,
        brand,
        font,
        left_mm,
        right_mm,
        header_rule_y_mm,
        footer_rule_y_mm,
        footer_content_top_mm,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn append_company_chrome_onest(
    ops: &mut Vec<Op>,
    brand: &PatientPdfBrand,
    font: &PdfFontHandle,
    left_mm: f32,
    right_mm: f32,
    header_rule_y_mm: f32,
    footer_rule_y_mm: f32,
    footer_content_top_mm: f32,
) {
    append_company_chrome_inner(
        ops,
        brand,
        font,
        left_mm,
        right_mm,
        header_rule_y_mm,
        footer_rule_y_mm,
        footer_content_top_mm,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_company_chrome_inner(
    ops: &mut Vec<Op>,
    brand: &PatientPdfBrand,
    font: &PdfFontHandle,
    left_mm: f32,
    right_mm: f32,
    header_rule_y_mm: f32,
    footer_rule_y_mm: f32,
    footer_content_top_mm: f32,
    use_onest: bool,
) {
    rect(
        ops,
        left_mm,
        header_rule_y_mm,
        right_mm - left_mm,
        0.22,
        header_rule_color(),
    );
    append_company_footer_inner(
        ops,
        brand,
        font,
        left_mm,
        right_mm,
        footer_rule_y_mm,
        footer_content_top_mm,
        use_onest,
    );
}

/// Invoices (client 2026-12-01): the company chrome with a second footer
/// column on the right — bank details and tax registration on every page.
#[allow(clippy::too_many_arguments)]
pub fn append_company_chrome_with_side_column(
    ops: &mut Vec<Op>,
    brand: &PatientPdfBrand,
    font: &PdfFontHandle,
    left_mm: f32,
    right_mm: f32,
    header_rule_y_mm: f32,
    footer_rule_y_mm: f32,
    footer_content_top_mm: f32,
    side_x_mm: f32,
    side_lines: &[String],
) {
    append_company_chrome_with_side_column_inner(
        ops,
        brand,
        font,
        left_mm,
        right_mm,
        header_rule_y_mm,
        footer_rule_y_mm,
        footer_content_top_mm,
        side_x_mm,
        side_lines,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn append_company_chrome_with_side_column_onest(
    ops: &mut Vec<Op>,
    brand: &PatientPdfBrand,
    font: &PdfFontHandle,
    left_mm: f32,
    right_mm: f32,
    header_rule_y_mm: f32,
    footer_rule_y_mm: f32,
    footer_content_top_mm: f32,
    side_x_mm: f32,
    side_lines: &[String],
) {
    append_company_chrome_with_side_column_inner(
        ops,
        brand,
        font,
        left_mm,
        right_mm,
        header_rule_y_mm,
        footer_rule_y_mm,
        footer_content_top_mm,
        side_x_mm,
        side_lines,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_company_chrome_with_side_column_inner(
    ops: &mut Vec<Op>,
    brand: &PatientPdfBrand,
    font: &PdfFontHandle,
    left_mm: f32,
    right_mm: f32,
    header_rule_y_mm: f32,
    footer_rule_y_mm: f32,
    footer_content_top_mm: f32,
    side_x_mm: f32,
    side_lines: &[String],
    use_onest: bool,
) {
    rect(
        ops,
        left_mm,
        header_rule_y_mm,
        right_mm - left_mm,
        0.22,
        header_rule_color(),
    );
    rect(
        ops,
        left_mm,
        footer_rule_y_mm,
        right_mm - left_mm,
        0.25,
        footer_rule_color(),
    );

    let logo_height_mm = 7.6;
    ops.extend(gmed_shared::pdf_logo::gmed_logo_ops(
        left_mm,
        footer_content_top_mm,
        logo_height_mm,
        rgb(0.06, 0.07, 0.08),
    ));
    let text_x_mm = left_mm + logo_height_mm * gmed_shared::pdf_logo::GMED_LOGO_ASPECT + 4.0;
    // Left company column + right bank/tax column separated by a clean 4 mm gutter.
    let company_width_mm = (side_x_mm - text_x_mm - 4.0).max(30.0);
    let company_lines = brand
        .footer_lines()
        .iter()
        .flat_map(|line| split_at_separators(line, company_width_mm, use_onest))
        .collect::<Vec<_>>();
    let side_width_mm = (right_mm - side_x_mm).max(30.0);
    let wrapped_side_lines = side_lines
        .iter()
        .flat_map(|line| wrap_side_footer_line(line, side_width_mm, use_onest))
        .collect::<Vec<_>>();
    let max_rows = company_lines
        .len()
        .min(5)
        .max(wrapped_side_lines.len().min(5));
    let line_step_mm = if max_rows >= 5 { 2.95 } else { 3.25 };
    let first_baseline_mm = footer_content_top_mm - 1.65;
    for (index, line) in company_lines.iter().take(5).enumerate() {
        text(
            ops,
            font,
            text_x_mm,
            first_baseline_mm - index as f32 * line_step_mm,
            &truncate_footer_mm(line, company_width_mm, use_onest),
        );
    }
    for (index, line) in wrapped_side_lines.iter().take(5).enumerate() {
        text(
            ops,
            font,
            side_x_mm,
            first_baseline_mm - index as f32 * line_step_mm,
            &truncate_footer_mm(line, side_width_mm, use_onest),
        );
    }
}

/// Continuation pages retain the company footer without repeating the letterhead.
pub fn append_company_footer(
    ops: &mut Vec<Op>,
    brand: &PatientPdfBrand,
    font: &PdfFontHandle,
    left_mm: f32,
    right_mm: f32,
    footer_rule_y_mm: f32,
    footer_content_top_mm: f32,
) {
    append_company_footer_inner(
        ops,
        brand,
        font,
        left_mm,
        right_mm,
        footer_rule_y_mm,
        footer_content_top_mm,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_company_footer_inner(
    ops: &mut Vec<Op>,
    brand: &PatientPdfBrand,
    font: &PdfFontHandle,
    left_mm: f32,
    right_mm: f32,
    footer_rule_y_mm: f32,
    footer_content_top_mm: f32,
    use_onest: bool,
) {
    append_footer_lines(
        ops,
        &brand.footer_lines(),
        font,
        left_mm,
        right_mm,
        footer_rule_y_mm,
        footer_content_top_mm,
        use_onest,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_footer_lines(
    ops: &mut Vec<Op>,
    lines: &[String],
    font: &PdfFontHandle,
    left_mm: f32,
    right_mm: f32,
    footer_rule_y_mm: f32,
    footer_content_top_mm: f32,
    use_onest: bool,
) {
    rect(
        ops,
        left_mm,
        footer_rule_y_mm,
        right_mm - left_mm,
        0.25,
        footer_rule_color(),
    );

    let logo_height_mm = 7.6;
    ops.extend(gmed_shared::pdf_logo::gmed_logo_ops(
        left_mm,
        footer_content_top_mm,
        logo_height_mm,
        rgb(0.06, 0.07, 0.08),
    ));
    let text_x_mm = left_mm + logo_height_mm * gmed_shared::pdf_logo::GMED_LOGO_ASPECT + 4.0;
    // The Onest page counter sits in the header. Only the older footer
    // layout needs to reserve space at the right.
    let counter_width_mm = if use_onest { 0.0 } else { 24.0 };
    let max_text_width_mm = (right_mm - text_x_mm - counter_width_mm).max(40.0);
    for (index, line) in lines.iter().take(3).enumerate() {
        text(
            ops,
            font,
            text_x_mm,
            footer_content_top_mm - 1.7 - index as f32 * 3.35,
            &truncate_footer_mm(line, max_text_width_mm, use_onest),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_does_not_repeat_the_responsible_person() {
        let brand = PatientPdfBrand {
            name: "GMED - Agentur für Patientenbetreuung Heorhii Hudiiev".into(),
            responsible_person: "c/o Heorhii Hudiiev".into(),
            ..Default::default()
        };
        assert_eq!(brand.identity_line().matches("Heorhii Hudiiev").count(), 1);
    }

    #[test]
    fn footer_uses_the_same_company_contact_labels_as_lead_pdfs() {
        for address in [
            "Albert-Schweitzer-Straße 56\n81735 München\nDeutschland",
            "Albert-Schweitzer-Straße 56\r\n81735 München\r\nDeutschland",
            " Albert-Schweitzer-Straße 56 \r\n\r\n81735 München\rDeutschland\n",
        ] {
            let brand = PatientPdfBrand {
                name: "GMED".into(),
                responsible_person: "Heorhii Hudiiev".into(),
                address: Some(address.into()),
                phone: Some("+49 1".into()),
                email: Some("mail@example.test".into()),
                website: Some("https://gmed-health.com/".into()),
            };
            assert_eq!(
                brand.footer_lines(),
                [
                    "GMED Heorhii Hudiiev",
                    "Albert-Schweitzer-Straße 56 — 81735 München — Deutschland",
                    "Tel.: +49 1 · E-Mail: mail@example.test · Web: gmed-health.com",
                ]
            );
        }
    }
}
