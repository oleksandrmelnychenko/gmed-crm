use super::*;

pub(super) const PDF_PAGE_WIDTH_MM: f32 = 210.0;
pub(super) const PDF_PAGE_HEIGHT_MM: f32 = 297.0;
pub(super) const PDF_LEFT_MARGIN_MM: f32 = 25.0;
pub(super) const PDF_RIGHT_MARGIN_MM: f32 = 20.0;
pub(super) const PDF_TOP_MARGIN_MM: f32 = 18.0;
pub(super) const PDF_LEGAL_TOP_MARGIN_MM: f32 = 36.5;
pub(super) const PDF_LEGAL_HEADER_REFERENCE_Y_MM: f32 = 278.0;
pub(super) const PDF_LEGAL_HEADER_RULE_Y_MM: f32 = 274.5;
pub(super) const PDF_LEGAL_CONTENT_BOTTOM_MM: f32 = 34.0;
pub(super) const PDF_LEGAL_FOOTER_RULE_Y_MM: f32 = 21.5;
pub(super) const PDF_LEGAL_FOOTER_CONTENT_TOP_MM: f32 = 18.5;
pub(super) const PDF_BOTTOM_MARGIN_MM: f32 = 16.0;
pub(super) const PDF_FOOTER_GAP_MM: f32 = 6.0;
pub(super) const PDF_CONTENT_WIDTH_MM: f32 =
    PDF_PAGE_WIDTH_MM - PDF_LEFT_MARGIN_MM - PDF_RIGHT_MARGIN_MM;

#[derive(Clone, Copy)]
pub(super) enum TreatmentPlanPdfColor {
    Primary,
    Body,
    Muted,
}

pub(super) fn treatment_plan_pdf_color(kind: TreatmentPlanPdfColor) -> Color {
    match kind {
        TreatmentPlanPdfColor::Primary => Color::Rgb(Rgb::new(0.976, 0.451, 0.086, None)),
        TreatmentPlanPdfColor::Muted => Color::Rgb(Rgb::new(0.47, 0.44, 0.42, None)),
        TreatmentPlanPdfColor::Body => Color::Rgb(Rgb::new(0.11, 0.10, 0.09, None)),
    }
}

pub(super) fn pt_to_mm(value: f32) -> f32 {
    value * 0.352_778
}

pub(super) fn approx_text_width_mm(text: &str, font_size_pt: f32) -> f32 {
    let em_total: f32 = text
        .chars()
        .map(|ch| match ch {
            ' ' => 0.28,
            '.' | ',' | ':' | ';' | '!' | '|' | 'i' | 'j' | 'l' => 0.28,
            '-' | '/' | '(' | ')' | 'f' | 't' | 'r' | 'I' => 0.36,
            '0'..='9' => 0.556,
            'm' | 'w' | 'M' | 'W' => 0.86,
            'A'..='Z' | 'Ä' | 'Ö' | 'Ü' => 0.70,
            'a'..='z' | 'ä' | 'ö' | 'ü' | 'ß' => 0.52,
            _ => 0.58,
        })
        .sum();
    pt_to_mm(font_size_pt) * em_total
}

pub(super) fn pdf_line_height_mm(size_pt: f32, multiplier: f32) -> f32 {
    pt_to_mm(size_pt * multiplier)
}

pub(super) fn parse_inline_bold_runs(text: &str) -> Vec<(String, bool)> {
    let mut runs = Vec::new();
    let mut rest = text;
    let mut bold = false;
    while let Some(index) = rest.find("**") {
        let (head, tail) = rest.split_at(index);
        if !head.is_empty() {
            runs.push((head.to_string(), bold));
        }
        let after = &tail[2..];
        if !bold && !after.contains("**") {
            runs.push((tail.to_string(), false));
            return runs;
        }
        bold = !bold;
        rest = after;
    }
    if !rest.is_empty() {
        runs.push((rest.to_string(), bold));
    }
    runs
}

pub(super) fn render_translation_markup(layout: &mut TreatmentPlanPdfLayout, text: &str) {
    for raw in text.replace("\r\n", "\n").lines() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            layout.spacer(3.0);
            continue;
        }
        if let Some(heading) = trimmed
            .strip_prefix("## ")
            .or_else(|| trimmed.strip_prefix("# "))
        {
            layout.text_block(
                &heading.replace("**", ""),
                13.0,
                true,
                0.0,
                TreatmentPlanPdfColor::Body,
                3.0,
                1.5,
            );
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            layout.text_block_rich(
                &format!("• {item}"),
                11.0,
                4.0,
                TreatmentPlanPdfColor::Body,
                0.6,
            );
            continue;
        }
        let numbered = trimmed.split_once(". ").filter(|(number, _)| {
            !number.is_empty() && number.len() <= 3 && number.bytes().all(|b| b.is_ascii_digit())
        });
        if numbered.is_some() {
            layout.text_block_rich(trimmed, 11.0, 4.0, TreatmentPlanPdfColor::Body, 0.6);
            continue;
        }
        layout.text_block_rich(trimmed, 11.0, 0.0, TreatmentPlanPdfColor::Body, 1.0);
    }
}

pub(super) fn wrap_text_to_width(
    text: &str,
    font_size_pt: f32,
    available_width_mm: f32,
) -> Vec<String> {
    let normalized = text.trim();
    if normalized.is_empty() {
        return Vec::new();
    }

    let average_char_width_mm = pt_to_mm(font_size_pt) * 0.54;
    let max_chars = ((available_width_mm / average_char_width_mm).floor() as usize).max(18);
    let mut lines = Vec::new();
    let mut current = String::new();

    for word in normalized.split_whitespace() {
        let projected_len = if current.is_empty() {
            word.chars().count()
        } else {
            current.chars().count() + 1 + word.chars().count()
        };

        if projected_len <= max_chars {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
            continue;
        }

        if !current.is_empty() {
            lines.push(current);
            current = String::new();
        }

        if word.chars().count() <= max_chars {
            current.push_str(word);
            continue;
        }

        let mut chunk = String::new();
        for ch in word.chars() {
            chunk.push(ch);
            if chunk.chars().count() >= max_chars {
                lines.push(chunk.clone());
                chunk.clear();
            }
        }
        current = chunk;
    }

    if !current.is_empty() {
        lines.push(current);
    }

    lines
}

pub(super) fn wrap_text_to_width_precise(
    text: &str,
    font_size_pt: f32,
    available_width_mm: f32,
) -> Vec<String> {
    wrap_text_measured(text, available_width_mm, |line| {
        approx_text_width_mm(line, font_size_pt)
    })
}

pub(super) fn wrap_text_measured(
    text: &str,
    available_width_mm: f32,
    measure: impl Fn(&str) -> f32,
) -> Vec<String> {
    let normalized = text.trim();
    if normalized.is_empty() {
        return Vec::new();
    }

    let mut lines = Vec::new();
    let mut current = String::new();

    for word in normalized.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if measure(&candidate) <= available_width_mm {
            current = candidate;
            continue;
        }

        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }

        if measure(word) <= available_width_mm {
            current.push_str(word);
            continue;
        }

        let mut chunk = String::new();
        for ch in word.chars() {
            let candidate = format!("{chunk}{ch}");
            if !chunk.is_empty() && measure(&candidate) > available_width_mm {
                lines.push(std::mem::take(&mut chunk));
            }
            chunk.push(ch);
        }
        current = chunk;
    }

    if !current.is_empty() {
        lines.push(current);
    }

    lines
}

pub(super) fn truncate_text_to_width(
    text: &str,
    font_size_pt: f32,
    available_width_mm: f32,
) -> String {
    let normalized = text.trim();
    let average_char_width_mm = pt_to_mm(font_size_pt) * 0.54;
    let max_chars = ((available_width_mm / average_char_width_mm).floor() as usize).max(18);
    if normalized.chars().count() <= max_chars {
        return normalized.to_string();
    }

    let visible_chars = max_chars.saturating_sub(3);
    format!(
        "{}...",
        normalized.chars().take(visible_chars).collect::<String>()
    )
}

pub(super) fn append_pdf_text_line(
    ops: &mut Vec<Op>,
    text: &str,
    x_mm: f32,
    y_mm: f32,
    size_pt: f32,
    font: &PdfFontHandle,
    color: TreatmentPlanPdfColor,
) {
    ops.push(Op::SetFont {
        font: font.clone(),
        size: Pt(size_pt),
    });
    ops.push(Op::StartTextSection);
    ops.push(Op::SetTextCursor {
        pos: Point::new(Mm(x_mm), Mm(y_mm)),
    });
    ops.push(Op::SetFillColor {
        col: treatment_plan_pdf_color(color),
    });
    ops.push(pdf_show_text_op(text, font));
    ops.push(Op::EndTextSection);
}

pub(super) fn append_pdf_justified_text_line(
    ops: &mut Vec<Op>,
    text: &str,
    x_mm: f32,
    y_mm: f32,
    size_pt: f32,
    target_width_mm: f32,
    font: &PdfFontHandle,
    color: TreatmentPlanPdfColor,
) {
    let word_gaps = text.split_whitespace().count().saturating_sub(1);
    let remaining_width_mm = (target_width_mm - approx_text_width_mm(text, size_pt)).max(0.0);
    if word_gaps == 0 || remaining_width_mm <= 0.1 {
        append_pdf_text_line(ops, text, x_mm, y_mm, size_pt, font, color);
        return;
    }

    let spacing_mm = remaining_width_mm / word_gaps as f32;
    if spacing_mm > 2.5 {
        append_pdf_text_line(ops, text, x_mm, y_mm, size_pt, font, color);
        return;
    }

    ops.push(Op::SetFont {
        font: font.clone(),
        size: Pt(size_pt),
    });
    ops.push(Op::StartTextSection);
    ops.push(Op::SetTextCursor {
        pos: Point::new(Mm(x_mm), Mm(y_mm)),
    });
    ops.push(Op::SetFillColor {
        col: treatment_plan_pdf_color(color),
    });
    ops.push(Op::SetWordSpacing {
        pt: pdf_mm_to_pt(spacing_mm),
    });
    ops.push(pdf_show_text_op(text, font));
    ops.push(Op::SetWordSpacing { pt: Pt(0.0) });
    ops.push(Op::EndTextSection);
}

pub(super) fn pdf_show_text_op(text: &str, font: &PdfFontHandle) -> Op {
    match font {
        PdfFontHandle::External(_) => Op::ShowText {
            items: vec![TextItem::Text(text.to_string())],
        },
        PdfFontHandle::Builtin(_) => win_ansi_show_text_op(text),
    }
}

pub(super) fn pdf_mm_to_pt(value: f32) -> Pt {
    Pt(value * 2.834_646)
}

pub(super) fn append_pdf_filled_rect(
    ops: &mut Vec<Op>,
    x_mm: f32,
    y_mm: f32,
    width_mm: f32,
    height_mm: f32,
    color: Color,
) {
    let rect = Rect {
        x: pdf_mm_to_pt(x_mm),
        y: pdf_mm_to_pt(y_mm),
        width: pdf_mm_to_pt(width_mm),
        height: pdf_mm_to_pt(height_mm),
        mode: Some(PaintMode::Fill),
        winding_order: Some(WindingOrder::NonZero),
    };
    ops.push(Op::SetFillColor { col: color });
    ops.push(Op::DrawPolygon {
        polygon: rect.to_polygon(),
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PdfPageStyle {
    Standard,
    Legal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PdfCellAlign {
    Left,
    Right,
}

pub(super) struct TreatmentPlanPdfLayout {
    pub(super) pages: Vec<PdfPage>,
    pub(super) page_ops: Vec<Op>,
    pub(super) page_number: usize,
    pub(super) y_mm: f32,
    pub(super) footer_text: String,
    pub(super) legal_footer_lines: Vec<String>,
    pub(super) document_reference: String,
    pub(super) page_style: PdfPageStyle,
    pub(super) regular_font: PdfFontHandle,
    pub(super) bold_font: PdfFontHandle,
    pub(super) signature_anchors: Vec<SignatureAnchor>,
}

impl TreatmentPlanPdfLayout {
    pub(super) fn new(
        footer_text: String,
        regular_font: PdfFontHandle,
        bold_font: PdfFontHandle,
    ) -> Self {
        Self {
            pages: Vec::new(),
            page_ops: Vec::new(),
            page_number: 1,
            y_mm: PDF_PAGE_HEIGHT_MM - PDF_TOP_MARGIN_MM,
            footer_text,
            legal_footer_lines: Vec::new(),
            document_reference: String::new(),
            page_style: PdfPageStyle::Standard,
            regular_font,
            bold_font,
            signature_anchors: Vec::new(),
        }
    }

    pub(super) fn new_legal(
        footer_lines: Vec<String>,
        regular_font: PdfFontHandle,
        bold_font: PdfFontHandle,
    ) -> Self {
        Self {
            pages: Vec::new(),
            page_ops: Vec::new(),
            page_number: 1,
            y_mm: PDF_PAGE_HEIGHT_MM - PDF_LEGAL_TOP_MARGIN_MM,
            footer_text: String::new(),
            legal_footer_lines: footer_lines,
            document_reference: String::new(),
            page_style: PdfPageStyle::Legal,
            regular_font,
            bold_font,
            signature_anchors: Vec::new(),
        }
    }

    pub(super) fn top_start_y_mm(&self) -> f32 {
        if self.page_style == PdfPageStyle::Legal {
            PDF_PAGE_HEIGHT_MM - PDF_LEGAL_TOP_MARGIN_MM
        } else {
            PDF_PAGE_HEIGHT_MM - PDF_TOP_MARGIN_MM
        }
    }

    pub(super) fn available_width(&self, indent_mm: f32) -> f32 {
        (PDF_CONTENT_WIDTH_MM - indent_mm).max(50.0)
    }

    pub(super) fn set_document_reference(&mut self, document_reference: &str) {
        self.document_reference = document_reference.trim().to_string();
    }

    pub(super) fn finish_page(&mut self) {
        if self.page_ops.is_empty() {
            return;
        }

        if !self.document_reference.is_empty() {
            let header_text = format!("Dokument-Nr.: {}", self.document_reference);
            let font_size_pt = 8.5;
            let text_width_mm = approx_text_width_mm(&header_text, font_size_pt);
            let text_x_mm =
                (PDF_PAGE_WIDTH_MM - PDF_RIGHT_MARGIN_MM - text_width_mm).max(PDF_LEFT_MARGIN_MM);
            let reference_y_mm = if self.page_style == PdfPageStyle::Legal {
                PDF_LEGAL_HEADER_REFERENCE_Y_MM
            } else {
                288.0
            };
            append_pdf_text_line(
                &mut self.page_ops,
                &header_text,
                text_x_mm,
                reference_y_mm,
                font_size_pt,
                &self.regular_font,
                TreatmentPlanPdfColor::Body,
            );
        }

        if self.page_style == PdfPageStyle::Legal {
            let accent = treatment_plan_pdf_color(TreatmentPlanPdfColor::Primary);
            append_pdf_filled_rect(
                &mut self.page_ops,
                PDF_LEFT_MARGIN_MM,
                PDF_LEGAL_HEADER_RULE_Y_MM,
                PDF_CONTENT_WIDTH_MM,
                0.25,
                accent.clone(),
            );
            append_pdf_filled_rect(
                &mut self.page_ops,
                PDF_LEFT_MARGIN_MM,
                PDF_LEGAL_FOOTER_RULE_Y_MM,
                PDF_CONTENT_WIDTH_MM,
                0.25,
                accent,
            );

            let logo_height_mm = 8.5;
            self.page_ops.extend(crate::pdf_logo::gmed_logo_ops(
                PDF_LEFT_MARGIN_MM,
                PDF_LEGAL_FOOTER_CONTENT_TOP_MM,
                logo_height_mm,
                Color::Rgb(Rgb::new(0.0, 0.0, 0.0, None)),
            ));
            let footer_text_x_mm =
                PDF_LEFT_MARGIN_MM + logo_height_mm * crate::pdf_logo::GMED_LOGO_ASPECT + 4.0;
            for (index, line) in self.legal_footer_lines.iter().take(3).enumerate() {
                let line = truncate_text_to_width(line, 6.3, 112.0);
                append_pdf_text_line(
                    &mut self.page_ops,
                    &line,
                    footer_text_x_mm,
                    16.8 - index as f32 * 3.35,
                    6.3,
                    &self.regular_font,
                    TreatmentPlanPdfColor::Muted,
                );
            }
        } else {
            append_pdf_text_line(
                &mut self.page_ops,
                &format!("{} · Page {}", self.footer_text, self.page_number),
                PDF_LEFT_MARGIN_MM,
                PDF_BOTTOM_MARGIN_MM,
                8.0,
                &self.regular_font,
                TreatmentPlanPdfColor::Muted,
            );
        }

        self.pages.push(PdfPage::new(
            Mm(PDF_PAGE_WIDTH_MM),
            Mm(PDF_PAGE_HEIGHT_MM),
            std::mem::take(&mut self.page_ops),
        ));
        self.page_number += 1;
        self.y_mm = self.top_start_y_mm();
    }

    pub(super) fn content_bottom_mm(&self) -> f32 {
        if self.page_style == PdfPageStyle::Legal {
            PDF_LEGAL_CONTENT_BOTTOM_MM
        } else {
            PDF_BOTTOM_MARGIN_MM + PDF_FOOTER_GAP_MM
        }
    }

    pub(super) fn ensure_space(&mut self, needed_mm: f32) {
        if self.y_mm - needed_mm < self.content_bottom_mm() {
            self.finish_page();
        }
    }

    pub(super) fn notice_box(&mut self, sections: &[(&str, &str)], before_mm: f32) {
        const TITLE_SIZE_PT: f32 = 8.5;
        const BODY_SIZE_PT: f32 = 7.5;
        const PADDING_MM: f32 = 3.0;
        const TEXT_INSET_MM: f32 = 4.0;
        const MIN_LINES_PER_PAGE: usize = 3;

        let text_width_mm = PDF_CONTENT_WIDTH_MM - TEXT_INSET_MM - PADDING_MM;
        let mut lines = Vec::<(String, bool, f32, f32)>::new();
        for (title, body) in sections {
            let section_gap_mm = if lines.is_empty() { 0.0 } else { 2.0 };
            let title_lines = wrap_text_to_width_precise(title, TITLE_SIZE_PT, text_width_mm);
            for (index, line) in title_lines.iter().enumerate() {
                lines.push((
                    line.clone(),
                    true,
                    pdf_line_height_mm(TITLE_SIZE_PT, 1.35),
                    if index == 0 { section_gap_mm } else { 0.0 },
                ));
            }
            for (index, line) in wrap_text_to_width_precise(body, BODY_SIZE_PT, text_width_mm)
                .into_iter()
                .enumerate()
            {
                lines.push((
                    line,
                    false,
                    pdf_line_height_mm(BODY_SIZE_PT, 1.35),
                    if index > 0 {
                        0.0
                    } else if title_lines.is_empty() {
                        section_gap_mm
                    } else {
                        0.8
                    },
                ));
            }
        }
        if lines.is_empty() {
            return;
        }
        if before_mm > 0.0 {
            self.spacer(before_mm);
        }

        let mut start = 0;
        let mut on_fresh_page = false;
        while start < lines.len() {
            let available_mm = self.y_mm - self.content_bottom_mm() - 2.0 * PADDING_MM;
            let mut count = 0;
            let mut height_mm = 0.0;
            for (offset, (_, _, line_height_mm, gap_mm)) in lines[start..].iter().enumerate() {
                let needed_mm = line_height_mm + if offset == 0 { 0.0 } else { *gap_mm };
                if height_mm + needed_mm > available_mm {
                    break;
                }
                height_mm += needed_mm;
                count += 1;
            }
            let mut rest = lines.len() - start - count;
            while count > 0 && rest > 0 && (rest == 1 || lines[start + count - 1].1) {
                let (_, _, line_height_mm, gap_mm) = &lines[start + count - 1];
                height_mm -= line_height_mm + if count == 1 { 0.0 } else { *gap_mm };
                count -= 1;
                rest += 1;
            }
            if count < MIN_LINES_PER_PAGE.min(lines.len() - start) && !on_fresh_page {
                self.finish_page();
                on_fresh_page = true;
                continue;
            }
            if count == 0 {
                count = 1;
                height_mm = lines[start].2;
            }

            let box_top_mm = self.y_mm;
            let box_height_mm = height_mm + 2.0 * PADDING_MM;
            append_pdf_filled_rect(
                &mut self.page_ops,
                PDF_LEFT_MARGIN_MM,
                box_top_mm - box_height_mm,
                PDF_CONTENT_WIDTH_MM,
                box_height_mm,
                Color::Rgb(Rgb::new(0.975, 0.975, 0.978, None)),
            );
            append_pdf_filled_rect(
                &mut self.page_ops,
                PDF_LEFT_MARGIN_MM,
                box_top_mm - box_height_mm,
                0.8,
                box_height_mm,
                treatment_plan_pdf_color(TreatmentPlanPdfColor::Primary),
            );
            let mut cursor_y_mm = box_top_mm - PADDING_MM;
            for (offset, (line, is_title, line_height_mm, gap_mm)) in
                lines[start..start + count].iter().enumerate()
            {
                if offset > 0 {
                    cursor_y_mm -= gap_mm;
                }
                let size_pt = if *is_title {
                    TITLE_SIZE_PT
                } else {
                    BODY_SIZE_PT
                };
                append_pdf_text_line(
                    &mut self.page_ops,
                    line,
                    PDF_LEFT_MARGIN_MM + TEXT_INSET_MM,
                    cursor_y_mm - pt_to_mm(size_pt),
                    size_pt,
                    if *is_title {
                        &self.bold_font
                    } else {
                        &self.regular_font
                    },
                    if *is_title {
                        TreatmentPlanPdfColor::Body
                    } else {
                        TreatmentPlanPdfColor::Muted
                    },
                );
                cursor_y_mm -= line_height_mm;
            }
            self.y_mm = box_top_mm - box_height_mm;
            start += count;
            on_fresh_page = false;
            if start < lines.len() {
                self.finish_page();
                on_fresh_page = true;
            }
        }
    }

    pub(super) fn page_break(&mut self) {
        self.finish_page();
    }

    pub(super) fn spacer(&mut self, amount_mm: f32) {
        if amount_mm <= 0.0 {
            return;
        }
        self.ensure_space(amount_mm);
        self.y_mm -= amount_mm;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn text_block(
        &mut self,
        text: &str,
        size_pt: f32,
        bold: bool,
        indent_mm: f32,
        color: TreatmentPlanPdfColor,
        before_mm: f32,
        after_mm: f32,
    ) {
        let lines = wrap_text_to_width(text, size_pt, self.available_width(indent_mm));
        if lines.is_empty() {
            return;
        }

        if before_mm > 0.0 {
            self.spacer(before_mm);
        }

        let line_height_mm = pdf_line_height_mm(size_pt, 1.45);
        let x_mm = PDF_LEFT_MARGIN_MM + indent_mm;
        let font = if bold {
            self.bold_font.clone()
        } else {
            self.regular_font.clone()
        };

        for line in lines {
            self.ensure_space(line_height_mm);
            append_pdf_text_line(
                &mut self.page_ops,
                &line,
                x_mm,
                self.y_mm,
                size_pt,
                &font,
                color,
            );
            self.y_mm -= line_height_mm;
        }

        if after_mm > 0.0 {
            self.spacer(after_mm);
        }
    }

    pub(super) fn text_block_rich(
        &mut self,
        text: &str,
        size_pt: f32,
        indent_mm: f32,
        color: TreatmentPlanPdfColor,
        after_mm: f32,
    ) {
        let runs = parse_inline_bold_runs(text);
        if runs.iter().all(|(value, _)| value.trim().is_empty()) {
            return;
        }
        let char_width_mm = pt_to_mm(size_pt) * 0.54;
        let available = self.available_width(indent_mm);
        let line_height_mm = pdf_line_height_mm(size_pt, 1.45);
        let x_start = PDF_LEFT_MARGIN_MM + indent_mm;

        let mut words: Vec<(String, bool)> = Vec::new();
        for (value, bold) in runs {
            for word in value.split_whitespace() {
                words.push((word.to_string(), bold));
            }
        }
        let mut lines: Vec<Vec<(String, bool)>> = vec![Vec::new()];
        let mut used_mm = 0.0f32;
        for (word, bold) in words {
            let width = word.chars().count() as f32 * char_width_mm * if bold { 1.14 } else { 1.0 };
            let space = if lines.last().is_some_and(|line| line.is_empty()) {
                0.0
            } else {
                char_width_mm
            };
            if used_mm + space + width > available
                && !lines.last().is_some_and(|line| line.is_empty())
            {
                lines.push(Vec::new());
                used_mm = 0.0;
            }
            used_mm += if lines.last().is_some_and(|line| line.is_empty()) {
                0.0
            } else {
                char_width_mm
            };
            used_mm += width;
            lines.last_mut().expect("line exists").push((word, bold));
        }

        for line in lines {
            self.ensure_space(line_height_mm);
            let mut x_mm = x_start;
            let mut segment = String::new();
            let mut segment_bold = false;
            let flush = |segment: &mut String,
                         bold: bool,
                         x_mm: &mut f32,
                         ops: &mut Vec<Op>,
                         y_mm: f32,
                         regular: &PdfFontHandle,
                         bold_font: &PdfFontHandle| {
                if segment.is_empty() {
                    return;
                }
                let font = if bold { bold_font } else { regular };
                append_pdf_text_line(ops, segment, *x_mm, y_mm, size_pt, font, color);
                *x_mm +=
                    segment.chars().count() as f32 * char_width_mm * if bold { 1.14 } else { 1.0 }
                        + char_width_mm * 0.35;
                segment.clear();
            };
            for (index, (word, bold)) in line.iter().enumerate() {
                if index > 0 && *bold != segment_bold {
                    segment.push(' ');
                    flush(
                        &mut segment,
                        segment_bold,
                        &mut x_mm,
                        &mut self.page_ops,
                        self.y_mm,
                        &self.regular_font,
                        &self.bold_font,
                    );
                } else if index > 0 {
                    segment.push(' ');
                }
                segment_bold = *bold;
                segment.push_str(word);
            }
            flush(
                &mut segment,
                segment_bold,
                &mut x_mm,
                &mut self.page_ops,
                self.y_mm,
                &self.regular_font,
                &self.bold_font,
            );
            self.y_mm -= line_height_mm;
        }
        if after_mm > 0.0 {
            self.spacer(after_mm);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn text_block_justified(
        &mut self,
        text: &str,
        size_pt: f32,
        bold: bool,
        indent_mm: f32,
        color: TreatmentPlanPdfColor,
        before_mm: f32,
        after_mm: f32,
    ) {
        let available_width_mm = self.available_width(indent_mm);
        let lines = wrap_text_to_width_precise(text, size_pt, available_width_mm);
        if lines.is_empty() {
            return;
        }

        if before_mm > 0.0 {
            self.spacer(before_mm);
        }

        let line_height_mm = pdf_line_height_mm(size_pt, 1.45);
        let x_mm = PDF_LEFT_MARGIN_MM + indent_mm;
        let font = if bold {
            self.bold_font.clone()
        } else {
            self.regular_font.clone()
        };
        let last_line_index = lines.len() - 1;

        for (line_index, line) in lines.into_iter().enumerate() {
            self.ensure_space(line_height_mm);
            if line_index == last_line_index {
                append_pdf_text_line(
                    &mut self.page_ops,
                    &line,
                    x_mm,
                    self.y_mm,
                    size_pt,
                    &font,
                    color,
                );
            } else {
                append_pdf_justified_text_line(
                    &mut self.page_ops,
                    &line,
                    x_mm,
                    self.y_mm,
                    size_pt,
                    available_width_mm,
                    &font,
                    color,
                );
            }
            self.y_mm -= line_height_mm;
        }

        if after_mm > 0.0 {
            self.spacer(after_mm);
        }
    }

    pub(super) fn table_header_row(&mut self, cells: &[(&str, f32, PdfCellAlign)]) {
        let upper = cells
            .iter()
            .map(|(text, width_mm, align)| (text.to_uppercase(), *width_mm, *align))
            .collect::<Vec<_>>();
        let borrowed = upper
            .iter()
            .map(|(text, width_mm, align)| (text.as_str(), *width_mm, *align))
            .collect::<Vec<_>>();
        self.table_row_styled(&borrowed, true, false, true, true, false, 4.0);
    }

    pub(super) fn table_row_aligned(
        &mut self,
        cells: &[(&str, f32, PdfCellAlign)],
        bold: bool,
        emphasized: bool,
    ) {
        self.table_row_styled(cells, bold, emphasized, false, true, false, 4.0);
    }

    pub(super) fn table_row_aligned_middle(
        &mut self,
        cells: &[(&str, f32, PdfCellAlign)],
        bold: bool,
        emphasized: bool,
    ) {
        self.table_row_styled(cells, bold, emphasized, false, true, true, 4.0);
    }

    pub(super) fn table_row_aligned_middle_compact(
        &mut self,
        cells: &[(&str, f32, PdfCellAlign)],
        bold: bool,
        emphasized: bool,
    ) {
        self.table_row_styled(cells, bold, emphasized, false, true, true, 2.0);
    }

    pub(super) fn table_row_aligned_middle_compact_without_rule(
        &mut self,
        cells: &[(&str, f32, PdfCellAlign)],
        bold: bool,
        emphasized: bool,
    ) {
        self.table_row_styled(cells, bold, emphasized, false, false, true, 2.0);
    }

    pub(super) fn table_localized_service_row(
        &mut self,
        sections: &[(String, String)],
        price: &str,
        service_width_weight: f32,
        price_width_weight: f32,
    ) {
        let total_width_weight = service_width_weight + price_width_weight;
        let width_scale = if total_width_weight > 0.0 {
            PDF_CONTENT_WIDTH_MM / total_width_weight
        } else {
            1.0
        };
        let service_width_mm = service_width_weight * width_scale;
        let price_width_mm = price_width_weight * width_scale;
        let available_service_width_mm = (service_width_mm - 4.0).max(12.0);
        let mut lines = Vec::<(String, bool, f32, f32)>::new();
        let mut has_previous_section = false;

        for (heading, description) in sections {
            let heading_lines =
                wrap_text_to_width_precise(heading, 9.0, available_service_width_mm);
            let description_lines =
                wrap_text_to_width_precise(description, 9.5, available_service_width_mm);
            if heading_lines.is_empty() && description_lines.is_empty() {
                continue;
            }

            let section_gap_mm = if has_previous_section { 1.5 } else { 0.0 };
            for (line_index, line) in heading_lines.iter().enumerate() {
                lines.push((
                    line.clone(),
                    true,
                    pdf_line_height_mm(9.0, 1.25),
                    if line_index == 0 { section_gap_mm } else { 0.0 },
                ));
            }
            for (line_index, line) in description_lines.iter().enumerate() {
                lines.push((
                    line.clone(),
                    false,
                    pdf_line_height_mm(9.5, 1.25),
                    if line_index == 0 {
                        if heading_lines.is_empty() {
                            section_gap_mm
                        } else {
                            0.8
                        }
                    } else {
                        0.0
                    },
                ));
            }
            has_previous_section = true;
        }

        if lines.is_empty() {
            return;
        }

        let content_height_mm: f32 = lines
            .iter()
            .map(|(_, _, line_height_mm, gap_before_mm)| line_height_mm + gap_before_mm)
            .sum();
        const KEEP_TOGETHER_LINES: usize = 6;
        const MIN_SPLIT_LINES: usize = 3;
        let price_font_size_pt = 9.5;
        let price_glyph_height_mm = pt_to_mm(price_font_size_pt);
        let min_row_height_mm = pdf_line_height_mm(price_font_size_pt, 1.25) + 4.0;
        if lines.len() <= KEEP_TOGETHER_LINES {
            self.ensure_space((content_height_mm + 4.0).max(min_row_height_mm) + 0.2);
        }

        let mut start = 0;
        let mut on_fresh_page = false;
        while start < lines.len() {
            let available_mm = self.y_mm - self.content_bottom_mm() - 4.2;
            let mut count = 0;
            let mut height_mm = 0.0;
            for (offset, (_, _, line_height_mm, gap_before_mm)) in lines[start..].iter().enumerate()
            {
                let needed_mm = line_height_mm + if offset == 0 { 0.0 } else { *gap_before_mm };
                if height_mm + needed_mm > available_mm {
                    break;
                }
                height_mm += needed_mm;
                count += 1;
            }
            let mut rest = lines.len() - start - count;
            while count > 0 && rest > 0 && (rest == 1 || lines[start + count - 1].1) {
                let (_, _, line_height_mm, gap_before_mm) = &lines[start + count - 1];
                height_mm -= line_height_mm + if count == 1 { 0.0 } else { *gap_before_mm };
                count -= 1;
                rest += 1;
            }
            if rest > 0 && count < MIN_SPLIT_LINES && !on_fresh_page {
                self.finish_page();
                on_fresh_page = true;
                continue;
            }
            if count == 0 {
                count = 1;
                height_mm = lines[start].2;
            }

            let is_first_segment = start == 0;
            let is_last_segment = start + count == lines.len();
            let segment_height_mm = if is_first_segment && is_last_segment {
                (height_mm + 4.0).max(min_row_height_mm)
            } else {
                height_mm + 4.0
            };
            let segment_top_mm = self.y_mm;
            let segment_bottom_mm = segment_top_mm - segment_height_mm;
            if is_last_segment {
                append_pdf_filled_rect(
                    &mut self.page_ops,
                    PDF_LEFT_MARGIN_MM,
                    segment_bottom_mm,
                    PDF_CONTENT_WIDTH_MM,
                    0.2,
                    Color::Rgb(Rgb::new(0.84, 0.83, 0.82, None)),
                );
            }

            let mut cursor_y_mm = segment_top_mm - 2.0;
            for (offset, (line, bold, line_height_mm, gap_before_mm)) in
                lines[start..start + count].iter().enumerate()
            {
                if offset > 0 {
                    cursor_y_mm -= gap_before_mm;
                }
                let font_size_pt = if *bold { 9.0 } else { 9.5 };
                let glyph_height_mm = pt_to_mm(font_size_pt);
                append_pdf_text_line(
                    &mut self.page_ops,
                    line,
                    PDF_LEFT_MARGIN_MM + 2.0,
                    cursor_y_mm - glyph_height_mm,
                    font_size_pt,
                    if *bold {
                        &self.bold_font
                    } else {
                        &self.regular_font
                    },
                    TreatmentPlanPdfColor::Body,
                );
                cursor_y_mm -= line_height_mm;
            }

            if is_first_segment {
                let price_x_mm = (PDF_LEFT_MARGIN_MM + service_width_mm + price_width_mm
                    - 2.0
                    - approx_text_width_mm(price, price_font_size_pt))
                .max(PDF_LEFT_MARGIN_MM + service_width_mm + 2.0);
                append_pdf_text_line(
                    &mut self.page_ops,
                    price,
                    price_x_mm,
                    segment_bottom_mm + (segment_height_mm - price_glyph_height_mm) / 2.0,
                    price_font_size_pt,
                    &self.regular_font,
                    TreatmentPlanPdfColor::Body,
                );
            }

            self.y_mm = segment_bottom_mm;
            start += count;
            on_fresh_page = false;
            if !is_last_segment {
                self.finish_page();
                on_fresh_page = true;
            }
        }
    }

    pub(super) fn table_row_styled(
        &mut self,
        cells: &[(&str, f32, PdfCellAlign)],
        bold: bool,
        emphasized: bool,
        header: bool,
        draw_body_rule: bool,
        vertically_centered: bool,
        row_padding_mm: f32,
    ) {
        if cells.is_empty() {
            return;
        }

        let total_width_mm: f32 = cells.iter().map(|(_, width_mm, _)| width_mm).sum();
        let width_scale = if total_width_mm > 0.0 {
            PDF_CONTENT_WIDTH_MM / total_width_mm
        } else {
            1.0
        };
        let cells = cells
            .iter()
            .map(|(text, width_mm, align)| (*text, width_mm * width_scale, *align))
            .collect::<Vec<_>>();

        let font_size_pt = if header {
            7.5
        } else if bold {
            9.0
        } else {
            9.5
        };
        let line_height_mm = pdf_line_height_mm(font_size_pt, 1.25);
        let wrapped_cells = cells
            .iter()
            .map(|(text, width_mm, _)| {
                wrap_text_to_width(text, font_size_pt, (width_mm - 4.0).max(12.0))
            })
            .collect::<Vec<_>>();
        let line_count = wrapped_cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let row_height_mm = line_count as f32 * line_height_mm + row_padding_mm;
        self.ensure_space(row_height_mm + 0.4);

        let row_top_mm = self.y_mm;
        let row_bottom_mm = row_top_mm - row_height_mm;
        if emphasized {
            append_pdf_filled_rect(
                &mut self.page_ops,
                PDF_LEFT_MARGIN_MM,
                row_bottom_mm,
                PDF_CONTENT_WIDTH_MM,
                row_height_mm,
                Color::Rgb(Rgb::new(1.0, 0.957, 0.929, None)),
            );
            append_pdf_filled_rect(
                &mut self.page_ops,
                PDF_LEFT_MARGIN_MM,
                row_top_mm - 0.4,
                PDF_CONTENT_WIDTH_MM,
                0.4,
                treatment_plan_pdf_color(TreatmentPlanPdfColor::Primary),
            );
        }
        if header {
            append_pdf_filled_rect(
                &mut self.page_ops,
                PDF_LEFT_MARGIN_MM,
                row_bottom_mm,
                PDF_CONTENT_WIDTH_MM,
                0.4,
                treatment_plan_pdf_color(TreatmentPlanPdfColor::Body),
            );
        } else if !emphasized && draw_body_rule {
            append_pdf_filled_rect(
                &mut self.page_ops,
                PDF_LEFT_MARGIN_MM,
                row_bottom_mm,
                PDF_CONTENT_WIDTH_MM,
                0.2,
                Color::Rgb(Rgb::new(0.84, 0.83, 0.82, None)),
            );
        }

        let font = if bold {
            self.bold_font.clone()
        } else {
            self.regular_font.clone()
        };
        let text_color = if header {
            TreatmentPlanPdfColor::Muted
        } else {
            TreatmentPlanPdfColor::Body
        };
        let mut x_mm = PDF_LEFT_MARGIN_MM;
        for ((_, width_mm, align), lines) in cells.iter().zip(wrapped_cells.iter()) {
            let first_line_offset_mm = if vertically_centered {
                let glyph_height_mm = font_size_pt * 0.352_778;
                let text_height_mm = if lines.is_empty() {
                    0.0
                } else {
                    glyph_height_mm + lines.len().saturating_sub(1) as f32 * line_height_mm
                };
                ((row_height_mm - text_height_mm) / 2.0).max(0.0) + glyph_height_mm
            } else {
                3.6
            };
            for (line_index, line) in lines.iter().enumerate() {
                let text_x_mm = match align {
                    PdfCellAlign::Left => x_mm + 2.0,
                    PdfCellAlign::Right => {
                        (x_mm + width_mm - 2.0 - approx_text_width_mm(line, font_size_pt))
                            .max(x_mm + 2.0)
                    }
                };
                append_pdf_text_line(
                    &mut self.page_ops,
                    line,
                    text_x_mm,
                    row_top_mm - first_line_offset_mm - line_index as f32 * line_height_mm,
                    font_size_pt,
                    &font,
                    text_color,
                );
            }
            x_mm += *width_mm;
        }
        self.y_mm = row_bottom_mm;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn text_block_centered(
        &mut self,
        text: &str,
        size_pt: f32,
        bold: bool,
        color: TreatmentPlanPdfColor,
        before_mm: f32,
        after_mm: f32,
    ) {
        let lines = wrap_text_to_width(text, size_pt, self.available_width(0.0));
        if lines.is_empty() {
            return;
        }

        if before_mm > 0.0 {
            self.spacer(before_mm);
        }

        let line_height_mm = pdf_line_height_mm(size_pt, 1.45);
        let font = if bold {
            self.bold_font.clone()
        } else {
            self.regular_font.clone()
        };
        for line in lines {
            self.ensure_space(line_height_mm);
            let width_mm = approx_text_width_mm(&line, size_pt);
            let x_mm = PDF_LEFT_MARGIN_MM + ((PDF_CONTENT_WIDTH_MM - width_mm) / 2.0).max(0.0);
            append_pdf_text_line(
                &mut self.page_ops,
                &line,
                x_mm,
                self.y_mm,
                size_pt,
                &font,
                color,
            );
            self.y_mm -= line_height_mm;
        }

        if after_mm > 0.0 {
            self.spacer(after_mm);
        }
    }

    pub(super) fn text_block_right(
        &mut self,
        text: &str,
        size_pt: f32,
        bold: bool,
        color: TreatmentPlanPdfColor,
        before_mm: f32,
        after_mm: f32,
    ) {
        let lines = wrap_text_to_width(text, size_pt, self.available_width(0.0));
        if lines.is_empty() {
            return;
        }

        if before_mm > 0.0 {
            self.spacer(before_mm);
        }

        let line_height_mm = pdf_line_height_mm(size_pt, 1.45);
        let font = if bold {
            self.bold_font.clone()
        } else {
            self.regular_font.clone()
        };
        for line in lines {
            self.ensure_space(line_height_mm);
            let width_mm = approx_text_width_mm(&line, size_pt);
            let x_mm = PDF_LEFT_MARGIN_MM + (PDF_CONTENT_WIDTH_MM - width_mm).max(0.0);
            append_pdf_text_line(
                &mut self.page_ops,
                &line,
                x_mm,
                self.y_mm,
                size_pt,
                &font,
                color,
            );
            self.y_mm -= line_height_mm;
        }

        if after_mm > 0.0 {
            self.spacer(after_mm);
        }
    }

    pub(super) fn key_value_rows_centered(
        &mut self,
        rows: &[(&str, &str)],
        size_pt: f32,
        before_mm: f32,
        after_mm: f32,
    ) {
        if rows.is_empty() {
            return;
        }

        if before_mm > 0.0 {
            self.spacer(before_mm);
        }

        let label_width_mm = rows
            .iter()
            .map(|(label, _)| approx_text_width_mm(&format!("{label}:"), size_pt))
            .fold(0.0, f32::max);
        let value_width_mm = rows
            .iter()
            .map(|(_, value)| approx_text_width_mm(value, size_pt))
            .fold(0.0, f32::max);
        let column_gap_mm = 4.0;
        let group_width_mm =
            (label_width_mm + column_gap_mm + value_width_mm).min(PDF_CONTENT_WIDTH_MM);
        let group_x_mm =
            PDF_LEFT_MARGIN_MM + ((PDF_CONTENT_WIDTH_MM - group_width_mm) / 2.0).max(0.0);
        let value_x_mm = group_x_mm + label_width_mm + column_gap_mm;
        let line_height_mm = pdf_line_height_mm(size_pt, 1.45);
        let font = self.regular_font.clone();

        for (label, value) in rows {
            self.ensure_space(line_height_mm);
            let label = format!("{label}:");
            let label_x_mm = group_x_mm + label_width_mm - approx_text_width_mm(&label, size_pt);
            append_pdf_text_line(
                &mut self.page_ops,
                &label,
                label_x_mm,
                self.y_mm,
                size_pt,
                &font,
                TreatmentPlanPdfColor::Body,
            );
            append_pdf_text_line(
                &mut self.page_ops,
                value,
                value_x_mm,
                self.y_mm,
                size_pt,
                &font,
                TreatmentPlanPdfColor::Body,
            );
            self.y_mm -= line_height_mm;
        }

        if after_mm > 0.0 {
            self.spacer(after_mm);
        }
    }

    pub(super) fn finish(mut self) -> Vec<PdfPage> {
        self.finish_page();
        if self.page_style == PdfPageStyle::Legal {
            let total_pages = self.pages.len();
            let regular_font = self.regular_font.clone();
            for (index, page) in self.pages.iter_mut().enumerate() {
                let label = format!("Seite: {}/{}", index + 1, total_pages);
                let width_mm = label.chars().count() as f32 * pt_to_mm(7.0) * 0.54;
                let x_mm =
                    (PDF_PAGE_WIDTH_MM - PDF_RIGHT_MARGIN_MM - width_mm).max(PDF_LEFT_MARGIN_MM);
                append_pdf_text_line(
                    &mut page.ops,
                    &label,
                    x_mm,
                    16.8,
                    7.0,
                    &regular_font,
                    TreatmentPlanPdfColor::Muted,
                );
            }
        }
        self.pages
    }
}

impl TreatmentPlanPdfLayout {
    pub(super) fn push_signature_anchor(
        &mut self,
        role: &str,
        x_mm: f32,
        y_mm: f32,
        width_mm: f32,
        height_mm: f32,
    ) {
        self.signature_anchors.push(SignatureAnchor {
            role: role.to_string(),
            page: self.page_number.saturating_sub(1),
            x_mm,
            y_mm,
            width_mm,
            height_mm,
            email: None,
        });
    }
}
