use gmed_pdf_core::patient_pdf_brand::A4_LETTERHEAD;
use gmed_pdf_core::patient_pdf_brand::{
    PatientPdfBrand, append_company_chrome, append_company_chrome_onest,
    append_company_chrome_with_side_column, append_company_chrome_with_side_column_onest,
    append_din5008_fold_marks,
};
use gmed_pdf_core::pdf_text::{
    onest_cap_height_mm, onest_descender_mm, onest_text_width_mm, unicode_cap_height_mm,
    unicode_descender_mm, unicode_show_text_op, unicode_text_width_mm, wrap_onest_text,
    wrap_unicode_text,
};
use gmed_shared::pdf_logo::gmed_logo_ops;
use printpdf::{
    Color, Mm, Op, PaintMode, PdfFontHandle, PdfPage, Point, Pt, Rect, Rgb, WindingOrder,
};

use super::types::{InvoicePdfCellAlign, InvoicePdfColor, InvoicePdfLayout};

pub const INVOICE_PDF_PAGE_WIDTH_MM: f32 = 210.0;

pub const INVOICE_PDF_PAGE_HEIGHT_MM: f32 = 297.0;

pub const INVOICE_PDF_LEFT_MARGIN_MM: f32 = A4_LETTERHEAD.left;

pub const INVOICE_PDF_RIGHT_MARGIN_MM: f32 = INVOICE_PDF_PAGE_WIDTH_MM - A4_LETTERHEAD.right;

pub const INVOICE_PDF_TOP_MARGIN_MM: f32 = 34.5;

pub const INVOICE_PDF_CONTENT_BOTTOM_MM: f32 = 31.5;

pub const INVOICE_PDF_HEADER_REFERENCE_Y_MM: f32 = 278.0;

pub const INVOICE_PDF_HEADER_RULE_Y_MM: f32 = A4_LETTERHEAD.header_rule;

pub const INVOICE_PDF_FOOTER_RULE_Y_MM: f32 = A4_LETTERHEAD.footer_rule;

pub const INVOICE_PDF_FOOTER_CONTENT_TOP_MM: f32 = A4_LETTERHEAD.footer_top;

/// Bank details and tax registration: the right footer column.
pub const INVOICE_PDF_FOOTER_SIDE_X_MM: f32 = 118.0;

/// The page counter sits in the header above «Dokument-Nr.», leaving the
/// footer its rows.
pub const INVOICE_PDF_PAGE_COUNTER_Y_MM: f32 = 282.5;

pub const INVOICE_PDF_HEADER_LOGO_TOP_MM: f32 = 284.5;

pub const INVOICE_PDF_HEADER_LOGO_HEIGHT_MM: f32 = 7.0;

pub const INVOICE_PDF_CELL_PAD_X_MM: f32 = 1.5;

pub const INVOICE_PDF_CONTENT_WIDTH_MM: f32 =
    INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_LEFT_MARGIN_MM - INVOICE_PDF_RIGHT_MARGIN_MM;

pub fn invoice_pdf_color(kind: InvoicePdfColor) -> Color {
    match kind {
        InvoicePdfColor::Primary => gmed_pdf_core::patient_pdf_brand::graphite(),
        InvoicePdfColor::Muted => gmed_pdf_core::patient_pdf_brand::muted(),
        InvoicePdfColor::Body => gmed_pdf_core::patient_pdf_brand::ink(),
    }
}

pub fn pt_to_mm(value: f32) -> f32 {
    value * 0.352_778
}

pub fn invoice_pdf_line_height_mm(size_pt: f32, multiplier: f32) -> f32 {
    pt_to_mm(size_pt * multiplier)
}

/// Height of a heading (text_block with `before_mm`) followed by one-line
/// label/value table rows, as `InvoicePdfLayout` draws them. Used to keep the
/// payment details on one page: an IBAN alone on the next page is easy to
/// miss when paying.
pub fn invoice_pdf_heading_with_rows_height_mm(
    heading_pt: f32,
    before_mm: f32,
    rows: usize,
) -> f32 {
    let row_mm = unicode_cap_height_mm(9.3, false) + unicode_descender_mm(9.3, false) + 4.4 + 0.4;
    before_mm + invoice_pdf_line_height_mm(heading_pt, 1.35) + rows as f32 * row_mm
}

pub fn invoice_pdf_mm_to_pt(value: f32) -> Pt {
    Pt(value * 2.834_646)
}

pub fn append_invoice_pdf_filled_rect(
    ops: &mut Vec<Op>,
    x_mm: f32,
    y_mm: f32,
    width_mm: f32,
    height_mm: f32,
    color: Color,
) {
    let rect = Rect {
        x: invoice_pdf_mm_to_pt(x_mm),
        y: invoice_pdf_mm_to_pt(y_mm),
        width: invoice_pdf_mm_to_pt(width_mm),
        height: invoice_pdf_mm_to_pt(height_mm),
        mode: Some(PaintMode::Fill),
        winding_order: Some(WindingOrder::NonZero),
    };
    ops.push(Op::SetFillColor { col: color });
    ops.push(Op::DrawPolygon {
        polygon: rect.to_polygon(),
    });
}

pub fn invoice_pdf_text_width_mm(text: &str, font_size_pt: f32) -> f32 {
    onest_text_width_mm(text, font_size_pt, false)
}

pub fn wrap_invoice_text(
    text: &str,
    font_size_pt: f32,
    available_width_mm: f32,
    bold: bool,
) -> Vec<String> {
    wrap_unicode_text(text, font_size_pt, available_width_mm, bold)
}

pub fn append_invoice_pdf_text_line(
    ops: &mut Vec<Op>,
    text: &str,
    x_mm: f32,
    y_mm: f32,
    size_pt: f32,
    font: &PdfFontHandle,
    color: InvoicePdfColor,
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
        col: invoice_pdf_color(color),
    });
    ops.push(unicode_show_text_op(text));
    ops.push(Op::EndTextSection);
}

pub fn invoice_pdf_footer_line(page_label: &str, page_number: usize, total_pages: usize) -> String {
    format!("{page_label}: {page_number}/{total_pages}")
}

/// Munich DIN 5008 totals for invoices, payment reminders and estimates.
/// Measure both columns before pagination. Some estimates use ranges and
/// a complete sentence as the label, so they need more than half a page width.
pub(crate) struct AccountingRow {
    pub(crate) height_mm: f32,
    x_mm: f32,
    font_size_pt: f32,
    baseline_mm: f32,
    line_height_mm: f32,
    top_rule_mm: f32,
    bottom_rule_mm: f32,
    label_lines: Vec<String>,
    value_lines: Vec<String>,
    bold: bool,
    emphasized: bool,
}

impl AccountingRow {
    pub(crate) fn new(label: &str, value: &str, bold: bool, emphasized: bool) -> Self {
        let font_size_pt = if emphasized { 10.6 } else { 8.9 };
        let bold = bold || emphasized;
        let line_height_mm = invoice_pdf_line_height_mm(font_size_pt, 1.3);
        let cap_mm = onest_cap_height_mm(font_size_pt, bold);
        let desc_mm = onest_descender_mm(font_size_pt, bold);
        let value_width = onest_text_width_mm(value, font_size_pt, bold).clamp(34.0, 60.0);
        let x_mm = if value_width > 34.0 || onest_text_width_mm(label, font_size_pt, bold) > 104.0 {
            A4_LETTERHEAD.left
        } else {
            A4_LETTERHEAD.left + 86.0
        };
        let label_width = A4_LETTERHEAD.right - x_mm - value_width - 2.0;
        let label_lines = wrap_onest_text(label, font_size_pt, label_width, bold);
        let value_lines = wrap_onest_text(value, font_size_pt, value_width, bold);
        let line_count = label_lines.len().max(value_lines.len()).max(1);
        let pad = if emphasized { 2.8 } else { 1.9 };
        let top_rule_mm = if emphasized { 0.45 } else { 0.0 };
        let bottom_rule_mm = if emphasized { 1.15 } else { 0.16 };
        let baseline_mm = top_rule_mm + pad + cap_mm;
        let height_mm =
            baseline_mm + (line_count - 1) as f32 * line_height_mm + desc_mm + pad + bottom_rule_mm;
        Self {
            height_mm,
            x_mm,
            font_size_pt,
            baseline_mm,
            line_height_mm,
            top_rule_mm,
            bottom_rule_mm,
            label_lines,
            value_lines,
            bold,
            emphasized,
        }
    }

    pub(crate) fn draw(
        &self,
        ops: &mut Vec<Op>,
        row_top_mm: f32,
        regular: &PdfFontHandle,
        bold: &PdfFontHandle,
    ) -> f32 {
        let row_bottom_mm = row_top_mm - self.height_mm;
        let ink = invoice_pdf_color(InvoicePdfColor::Body);

        if self.emphasized {
            append_invoice_pdf_filled_rect(
                ops,
                self.x_mm,
                row_top_mm - self.top_rule_mm,
                A4_LETTERHEAD.right - self.x_mm,
                self.top_rule_mm,
                ink.clone(),
            );
            // Classic German accounting double underline below the final payable total.
            append_invoice_pdf_filled_rect(
                ops,
                self.x_mm,
                row_bottom_mm + 0.85,
                A4_LETTERHEAD.right - self.x_mm,
                0.28,
                ink.clone(),
            );
            append_invoice_pdf_filled_rect(
                ops,
                self.x_mm,
                row_bottom_mm,
                A4_LETTERHEAD.right - self.x_mm,
                0.35,
                ink,
            );
        } else {
            append_invoice_pdf_filled_rect(
                ops,
                self.x_mm,
                row_bottom_mm,
                A4_LETTERHEAD.right - self.x_mm,
                self.bottom_rule_mm,
                Color::Rgb(Rgb::new(0.92, 0.93, 0.95, None)),
            );
        }

        let font = if self.bold { bold } else { regular };
        let first_baseline = row_top_mm - self.baseline_mm;
        for (lines, right) in [(&self.label_lines, false), (&self.value_lines, true)] {
            for (idx, line) in lines.iter().enumerate() {
                let x = if right {
                    A4_LETTERHEAD.right - onest_text_width_mm(line, self.font_size_pt, self.bold)
                } else {
                    self.x_mm
                };
                append_invoice_pdf_text_line(
                    ops,
                    line,
                    x,
                    first_baseline - idx as f32 * self.line_height_mm,
                    self.font_size_pt,
                    font,
                    if right || self.bold {
                        InvoicePdfColor::Body
                    } else {
                        InvoicePdfColor::Muted
                    },
                );
            }
        }
        row_bottom_mm
    }
}

impl InvoicePdfLayout {
    pub fn new(
        document_reference: String,
        brand: PatientPdfBrand,
        page_label: String,
        regular_font: PdfFontHandle,
        bold_font: PdfFontHandle,
    ) -> Self {
        Self::with_typography(
            document_reference,
            brand,
            page_label,
            regular_font,
            bold_font,
            false,
            false,
        )
    }

    pub fn new_onest(
        document_reference: String,
        brand: PatientPdfBrand,
        page_label: String,
        regular_font: PdfFontHandle,
        bold_font: PdfFontHandle,
    ) -> Self {
        Self::with_typography(
            document_reference,
            brand,
            page_label,
            regular_font,
            bold_font,
            true,
            true,
        )
    }

    pub fn with_typography(
        document_reference: String,
        brand: PatientPdfBrand,
        page_label: String,
        regular_font: PdfFontHandle,
        bold_font: PdfFontHandle,
        use_onest: bool,
        show_fold_marks: bool,
    ) -> Self {
        Self {
            pages: Vec::new(),
            page_ops: Vec::new(),
            y_mm: INVOICE_PDF_PAGE_HEIGHT_MM - INVOICE_PDF_TOP_MARGIN_MM,
            document_reference,
            brand,
            page_label,
            regular_font,
            bold_font,
            footer_side_lines: Vec::new(),
            active_table_header: None,
            use_onest,
            show_fold_marks,
            is_probe: false,
        }
    }

    pub fn text_width(&self, text: &str, size_pt: f32, bold: bool) -> f32 {
        if self.use_onest {
            onest_text_width_mm(text, size_pt, bold)
        } else {
            unicode_text_width_mm(text, size_pt, bold)
        }
    }

    pub fn cap_height(&self, size_pt: f32, bold: bool) -> f32 {
        if self.use_onest {
            onest_cap_height_mm(size_pt, bold)
        } else {
            unicode_cap_height_mm(size_pt, bold)
        }
    }

    pub fn descender(&self, size_pt: f32, bold: bool) -> f32 {
        if self.use_onest {
            onest_descender_mm(size_pt, bold)
        } else {
            unicode_descender_mm(size_pt, bold)
        }
    }

    pub fn wrap_text(
        &self,
        text: &str,
        size_pt: f32,
        max_width_mm: f32,
        bold: bool,
    ) -> Vec<String> {
        if self.use_onest {
            wrap_onest_text(text, size_pt, max_width_mm, bold)
        } else {
            wrap_invoice_text(text, size_pt, max_width_mm, bold)
        }
    }

    pub fn set_footer_side_lines(&mut self, lines: Vec<String>) {
        self.footer_side_lines = lines;
    }

    pub fn set_active_table_header(&mut self, cells: &[(&str, f32, InvoicePdfCellAlign)]) {
        self.active_table_header = Some(
            cells
                .iter()
                .map(|(text, width, align)| ((*text).to_string(), *width, *align))
                .collect(),
        );
    }

    pub fn clear_active_table_header(&mut self) {
        self.active_table_header = None;
    }

    pub fn available_width(&self, indent_mm: f32) -> f32 {
        (INVOICE_PDF_CONTENT_WIDTH_MM - indent_mm).max(50.0)
    }

    pub fn finish_page(&mut self) {
        if self.page_ops.is_empty() {
            return;
        }

        let reference = format!("Dokument-Nr.: {}", self.document_reference);
        let reference_size_pt = 8.2;
        let reference_x_mm = (INVOICE_PDF_PAGE_WIDTH_MM
            - INVOICE_PDF_RIGHT_MARGIN_MM
            - self.text_width(&reference, reference_size_pt, self.use_onest))
        .max(INVOICE_PDF_LEFT_MARGIN_MM);
        append_invoice_pdf_text_line(
            &mut self.page_ops,
            &reference,
            reference_x_mm,
            INVOICE_PDF_HEADER_REFERENCE_Y_MM,
            reference_size_pt,
            if self.use_onest {
                &self.bold_font
            } else {
                &self.regular_font
            },
            InvoicePdfColor::Body,
        );
        if self.show_fold_marks {
            append_din5008_fold_marks(&mut self.page_ops);
        }
        // The GMED logo heads every page (client 2026-12-01).
        self.page_ops.extend(gmed_logo_ops(
            INVOICE_PDF_LEFT_MARGIN_MM,
            INVOICE_PDF_HEADER_LOGO_TOP_MM,
            INVOICE_PDF_HEADER_LOGO_HEIGHT_MM,
            Color::Rgb(Rgb::new(0.05, 0.06, 0.07, None)),
        ));
        if self.footer_side_lines.is_empty() {
            if self.use_onest {
                append_company_chrome_onest(
                    &mut self.page_ops,
                    &self.brand,
                    &self.regular_font,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_RIGHT_MARGIN_MM,
                    INVOICE_PDF_HEADER_RULE_Y_MM,
                    INVOICE_PDF_FOOTER_RULE_Y_MM,
                    INVOICE_PDF_FOOTER_CONTENT_TOP_MM,
                );
            } else {
                append_company_chrome(
                    &mut self.page_ops,
                    &self.brand,
                    &self.regular_font,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_RIGHT_MARGIN_MM,
                    INVOICE_PDF_HEADER_RULE_Y_MM,
                    INVOICE_PDF_FOOTER_RULE_Y_MM,
                    INVOICE_PDF_FOOTER_CONTENT_TOP_MM,
                );
            }
        } else if self.use_onest {
            append_company_chrome_with_side_column_onest(
                &mut self.page_ops,
                &self.brand,
                &self.regular_font,
                INVOICE_PDF_LEFT_MARGIN_MM,
                INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_RIGHT_MARGIN_MM,
                INVOICE_PDF_HEADER_RULE_Y_MM,
                INVOICE_PDF_FOOTER_RULE_Y_MM,
                INVOICE_PDF_FOOTER_CONTENT_TOP_MM,
                INVOICE_PDF_FOOTER_SIDE_X_MM,
                &self.footer_side_lines,
            );
        } else {
            append_company_chrome_with_side_column(
                &mut self.page_ops,
                &self.brand,
                &self.regular_font,
                INVOICE_PDF_LEFT_MARGIN_MM,
                INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_RIGHT_MARGIN_MM,
                INVOICE_PDF_HEADER_RULE_Y_MM,
                INVOICE_PDF_FOOTER_RULE_Y_MM,
                INVOICE_PDF_FOOTER_CONTENT_TOP_MM,
                INVOICE_PDF_FOOTER_SIDE_X_MM,
                &self.footer_side_lines,
            );
        }

        self.pages.push(PdfPage::new(
            Mm(INVOICE_PDF_PAGE_WIDTH_MM),
            Mm(INVOICE_PDF_PAGE_HEIGHT_MM),
            std::mem::take(&mut self.page_ops),
        ));
        self.y_mm = INVOICE_PDF_PAGE_HEIGHT_MM - INVOICE_PDF_TOP_MARGIN_MM;
    }

    pub fn ensure_space(&mut self, needed_mm: f32) -> bool {
        if self.y_mm - needed_mm < INVOICE_PDF_CONTENT_BOTTOM_MM {
            self.finish_page();
            return true;
        }
        false
    }

    pub fn spacer(&mut self, amount_mm: f32) {
        if amount_mm <= 0.0 {
            return;
        }
        self.ensure_space(amount_mm);
        self.y_mm -= amount_mm;
    }

    /// The height `render` takes, drawn on a page without an end.
    pub fn measured_height(&self, render: impl FnOnce(&mut Self)) -> f32 {
        const PROBE_TOP_MM: f32 = 10_000.0;
        let mut probe = Self {
            pages: Vec::new(),
            page_ops: Vec::new(),
            y_mm: PROBE_TOP_MM,
            document_reference: String::new(),
            brand: self.brand.clone(),
            page_label: String::new(),
            regular_font: self.regular_font.clone(),
            bold_font: self.bold_font.clone(),
            footer_side_lines: Vec::new(),
            active_table_header: None,
            use_onest: self.use_onest,
            show_fold_marks: false,
            is_probe: true,
        };
        render(&mut probe);
        PROBE_TOP_MM - probe.y_mm
    }

    /// Starts the next page when a block of `height_mm` does not fit below
    /// but fits on an empty page, so the block is not split.
    pub fn keep_together(&mut self, height_mm: f32) {
        let page_top_mm = INVOICE_PDF_PAGE_HEIGHT_MM - INVOICE_PDF_TOP_MARGIN_MM;
        // A row asks for 0.4 mm below it (see `table_row`).
        let needed_mm = height_mm + 0.4;
        if self.y_mm < page_top_mm
            && self.y_mm - needed_mm < INVOICE_PDF_CONTENT_BOTTOM_MM
            && needed_mm <= page_top_mm - INVOICE_PDF_CONTENT_BOTTOM_MM
        {
            self.finish_page();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_block(
        &mut self,
        text: &str,
        size_pt: f32,
        bold: bool,
        indent_mm: f32,
        color: InvoicePdfColor,
        before_mm: f32,
        after_mm: f32,
    ) {
        let lines = self.wrap_text(text, size_pt, self.available_width(indent_mm), bold);
        if lines.is_empty() {
            return;
        }

        if before_mm > 0.0 {
            self.spacer(before_mm);
        }

        let line_height_mm = invoice_pdf_line_height_mm(size_pt, 1.35);
        let cap_mm = self.cap_height(size_pt, bold);
        let x_mm = INVOICE_PDF_LEFT_MARGIN_MM + indent_mm;
        let font = if bold {
            self.bold_font.clone()
        } else {
            self.regular_font.clone()
        };

        for line in lines {
            self.ensure_space(line_height_mm);
            append_invoice_pdf_text_line(
                &mut self.page_ops,
                &line,
                x_mm,
                self.y_mm - cap_mm,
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

    /// A line set at the bottom of the last page, right above the footer
    /// (owner 2026-12-13); on a full page it moves to the next one.
    pub fn text_above_footer(&mut self, text: &str, size_pt: f32, color: InvoicePdfColor) {
        let lines = self.wrap_text(text, size_pt, self.available_width(0.0), false);
        if lines.is_empty() {
            return;
        }
        let line_height_mm = invoice_pdf_line_height_mm(size_pt, 1.35);
        let cap_mm = self.cap_height(size_pt, false);
        let desc_mm = self.descender(size_pt, false);
        let visual_height_mm =
            (lines.len().saturating_sub(1) as f32) * line_height_mm + cap_mm + desc_mm;
        // Seat the note directly above the footer divider rule.
        let anchor_top_mm = INVOICE_PDF_FOOTER_RULE_Y_MM + 2.0 + visual_height_mm;
        if self.y_mm - 3.5 < anchor_top_mm {
            self.finish_page();
        }
        let mut cursor_top_mm = self.y_mm.min(anchor_top_mm);
        let font = self.regular_font.clone();
        for line in lines {
            append_invoice_pdf_text_line(
                &mut self.page_ops,
                &line,
                INVOICE_PDF_LEFT_MARGIN_MM,
                cursor_top_mm - cap_mm,
                size_pt,
                &font,
                color,
            );
            cursor_top_mm -= line_height_mm;
        }
        self.y_mm = cursor_top_mm;
    }

    /// Munich DIN 5008 B two-column header: left envelope-window address block
    /// (return line + recipient) and right frameless key-value metadata rows.
    pub fn din5008_header(
        &mut self,
        sender_line: &str,
        recipient_heading: &str,
        recipient_name: &str,
        recipient_lines: &[String],
        recipient_vat_id: Option<&str>,
        meta_cells: &[(&str, String)],
    ) {
        const LEFT_COL_WIDTH_MM: f32 = 85.0;
        const RIGHT_COL_X_MM: f32 = INVOICE_PDF_LEFT_MARGIN_MM + 90.0;
        const RIGHT_COL_WIDTH_MM: f32 = INVOICE_PDF_CONTENT_WIDTH_MM - 90.0; // 84.0 mm
        const RIGHT_COL_END_X_MM: f32 = RIGHT_COL_X_MM + RIGHT_COL_WIDTH_MM;

        let top_y_mm = self.y_mm;
        let regular = self.regular_font.clone();
        let bold = self.bold_font.clone();

        // ── Left column: return address line + hairline + recipient ──
        let mut left_y = top_y_mm;
        let sender_pt = [6.0_f32, 5.8, 5.6, 5.4]
            .into_iter()
            .find(|&pt| self.text_width(sender_line, pt, false) <= LEFT_COL_WIDTH_MM)
            .unwrap_or(5.4);
        let sender_cap = self.cap_height(sender_pt, false);
        let sender_step = invoice_pdf_line_height_mm(sender_pt, 1.32);
        for line in self.wrap_text(sender_line, sender_pt, LEFT_COL_WIDTH_MM, false) {
            append_invoice_pdf_text_line(
                &mut self.page_ops,
                &line,
                INVOICE_PDF_LEFT_MARGIN_MM,
                left_y - sender_cap,
                sender_pt,
                &regular,
                InvoicePdfColor::Muted,
            );
            left_y -= sender_step;
        }
        left_y -= 0.8;
        append_invoice_pdf_filled_rect(
            &mut self.page_ops,
            INVOICE_PDF_LEFT_MARGIN_MM,
            left_y,
            LEFT_COL_WIDTH_MM,
            0.2,
            Color::Rgb(Rgb::new(0.84, 0.86, 0.88, None)),
        );
        left_y -= 2.6;

        let label_pt = 6.6;
        let label_cap = self.cap_height(label_pt, false);
        append_invoice_pdf_text_line(
            &mut self.page_ops,
            recipient_heading,
            INVOICE_PDF_LEFT_MARGIN_MM,
            left_y - label_cap,
            label_pt,
            &regular,
            InvoicePdfColor::Muted,
        );
        left_y -= invoice_pdf_line_height_mm(label_pt, 1.35) + 0.6;

        let name_pt = 10.0;
        let name_cap = self.cap_height(name_pt, true);
        let name_step = invoice_pdf_line_height_mm(name_pt, 1.32);
        for line in self.wrap_text(recipient_name, name_pt, LEFT_COL_WIDTH_MM, true) {
            append_invoice_pdf_text_line(
                &mut self.page_ops,
                &line,
                INVOICE_PDF_LEFT_MARGIN_MM,
                left_y - name_cap,
                name_pt,
                &bold,
                InvoicePdfColor::Body,
            );
            left_y -= name_step;
        }
        left_y -= 0.4;

        let addr_pt = 9.4;
        let addr_cap = self.cap_height(addr_pt, false);
        let addr_step = invoice_pdf_line_height_mm(addr_pt, 1.38);
        for raw_line in recipient_lines {
            for line in self.wrap_text(raw_line, addr_pt, LEFT_COL_WIDTH_MM, false) {
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    &line,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    left_y - addr_cap,
                    addr_pt,
                    &regular,
                    InvoicePdfColor::Body,
                );
                left_y -= addr_step;
            }
        }
        if let Some(vat_id) = recipient_vat_id {
            left_y -= 0.8;
            let vat_pt = 8.4;
            let vat_cap = self.cap_height(vat_pt, false);
            let vat_step = invoice_pdf_line_height_mm(vat_pt, 1.32);
            for line in self.wrap_text(vat_id, vat_pt, LEFT_COL_WIDTH_MM, false) {
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    &line,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    left_y - vat_cap,
                    vat_pt,
                    &regular,
                    InvoicePdfColor::Body,
                );
                left_y -= vat_step;
            }
        }

        // ── Right column: frameless DIN 5008 key-value metadata rows ──
        let mut right_y = top_y_mm - 3.0;
        let meta_pt = 8.2;
        let meta_cap = self.cap_height(meta_pt, false);
        let meta_val_cap = self.cap_height(meta_pt, true);
        let meta_desc = self.descender(meta_pt, true);
        let meta_step = invoice_pdf_line_height_mm(meta_pt, 1.32);
        let row_pad_bottom = 1.5;
        let row_gap = 1.4;
        let hairline = Color::Rgb(Rgb::new(0.92, 0.93, 0.95, None));

        for (index, (label, value)) in meta_cells.iter().enumerate() {
            let label_w = self.text_width(label, meta_pt, false);
            let value_w = self.text_width(value, meta_pt, true);
            if label_w + value_w + 4.0 <= RIGHT_COL_WIDTH_MM {
                let baseline = right_y - meta_cap.max(meta_val_cap);
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    label,
                    RIGHT_COL_X_MM,
                    baseline,
                    meta_pt,
                    &regular,
                    InvoicePdfColor::Muted,
                );
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    value,
                    (RIGHT_COL_END_X_MM - value_w).max(RIGHT_COL_X_MM),
                    baseline,
                    meta_pt,
                    &bold,
                    InvoicePdfColor::Body,
                );
                right_y = baseline - meta_desc - row_pad_bottom;
            } else {
                // Long label or long value: stack cleanly right-aligned so nothing overlaps.
                let label_lines = self.wrap_text(label, meta_pt, RIGHT_COL_WIDTH_MM, false);
                for line in &label_lines {
                    append_invoice_pdf_text_line(
                        &mut self.page_ops,
                        line,
                        RIGHT_COL_X_MM,
                        right_y - meta_cap,
                        meta_pt,
                        &regular,
                        InvoicePdfColor::Muted,
                    );
                    right_y -= meta_step;
                }
                let value_lines = self.wrap_text(value, meta_pt, RIGHT_COL_WIDTH_MM, true);
                for line in &value_lines {
                    let w = self.text_width(line, meta_pt, true);
                    append_invoice_pdf_text_line(
                        &mut self.page_ops,
                        line,
                        (RIGHT_COL_END_X_MM - w).max(RIGHT_COL_X_MM),
                        right_y - meta_val_cap,
                        meta_pt,
                        &bold,
                        InvoicePdfColor::Body,
                    );
                    right_y -= meta_step;
                }
                right_y -= 0.4;
            }
            if index + 1 < meta_cells.len() {
                append_invoice_pdf_filled_rect(
                    &mut self.page_ops,
                    RIGHT_COL_X_MM,
                    right_y,
                    RIGHT_COL_WIDTH_MM,
                    0.16,
                    hairline.clone(),
                );
                right_y -= row_gap;
            }
        }

        self.y_mm = left_y.min(right_y) - 7.0;
    }

    /// Two-column card of labelled values. Each label sits above its value and
    /// long values wrap instead of being cut: identifiers such as the invoice
    /// or order number must be printed in full.
    pub fn meta_grid(&mut self, cells: &[(&str, String)]) {
        if cells.is_empty() {
            return;
        }
        const COLUMN_GAP_MM: f32 = 8.0;
        const CARD_PADDING_X_MM: f32 = 4.5;
        const CARD_PADDING_Y_MM: f32 = 3.5;
        const ROW_GAP_MM: f32 = 2.6;
        const LABEL_VALUE_GAP_MM: f32 = 1.2;
        const LABEL_SIZE_PT: f32 = 7.0;
        const VALUE_SIZE_PT: f32 = 9.5;

        let label_cap_mm = unicode_cap_height_mm(LABEL_SIZE_PT, false);
        let value_cap_mm = unicode_cap_height_mm(VALUE_SIZE_PT, true);
        let value_desc_mm = unicode_descender_mm(VALUE_SIZE_PT, true);
        let value_line_height_mm = invoice_pdf_line_height_mm(VALUE_SIZE_PT, 1.3);
        let column_width_mm =
            (INVOICE_PDF_CONTENT_WIDTH_MM - CARD_PADDING_X_MM * 2.0 - COLUMN_GAP_MM) / 2.0;
        let wrapped = cells
            .iter()
            .map(|(_, value)| {
                let lines = wrap_invoice_text(value, VALUE_SIZE_PT, column_width_mm, true);
                if lines.is_empty() {
                    vec!["—".to_string()]
                } else {
                    lines
                }
            })
            .collect::<Vec<_>>();
        let row_heights = wrapped
            .chunks(2)
            .map(|row| {
                let lines = row.iter().map(Vec::len).max().unwrap_or(1);
                label_cap_mm
                    + LABEL_VALUE_GAP_MM
                    + (lines.saturating_sub(1) as f32) * value_line_height_mm
                    + value_cap_mm
                    + value_desc_mm
            })
            .collect::<Vec<_>>();
        let card_height_mm = CARD_PADDING_Y_MM * 2.0
            + row_heights.iter().sum::<f32>()
            + ROW_GAP_MM * (row_heights.len().saturating_sub(1)) as f32;

        self.spacer(2.5);
        self.ensure_space(card_height_mm);
        let card_top_mm = self.y_mm;
        let card_bottom_mm = card_top_mm - card_height_mm;
        append_invoice_pdf_filled_rect(
            &mut self.page_ops,
            INVOICE_PDF_LEFT_MARGIN_MM,
            card_bottom_mm,
            INVOICE_PDF_CONTENT_WIDTH_MM,
            card_height_mm,
            Color::Rgb(Rgb::new(0.968, 0.970, 0.973, None)),
        );
        let border = Color::Rgb(Rgb::new(0.86, 0.87, 0.88, None));
        for (x_mm, y_mm, width_mm, height_mm) in [
            (
                INVOICE_PDF_LEFT_MARGIN_MM,
                card_top_mm - 0.2,
                INVOICE_PDF_CONTENT_WIDTH_MM,
                0.2,
            ),
            (
                INVOICE_PDF_LEFT_MARGIN_MM,
                card_bottom_mm,
                INVOICE_PDF_CONTENT_WIDTH_MM,
                0.2,
            ),
            (
                INVOICE_PDF_LEFT_MARGIN_MM,
                card_bottom_mm,
                0.2,
                card_height_mm,
            ),
            (
                INVOICE_PDF_LEFT_MARGIN_MM + INVOICE_PDF_CONTENT_WIDTH_MM - 0.2,
                card_bottom_mm,
                0.2,
                card_height_mm,
            ),
        ] {
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                x_mm,
                y_mm,
                width_mm,
                height_mm,
                border.clone(),
            );
        }

        let mut row_top_mm = card_top_mm - CARD_PADDING_Y_MM;
        for (row_index, row_height_mm) in row_heights.iter().enumerate() {
            for column in 0..2 {
                let index = row_index * 2 + column;
                let (Some((label, _)), Some(lines)) = (cells.get(index), wrapped.get(index)) else {
                    continue;
                };
                let text_x_mm = INVOICE_PDF_LEFT_MARGIN_MM
                    + CARD_PADDING_X_MM
                    + column as f32 * (column_width_mm + COLUMN_GAP_MM);
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    label,
                    text_x_mm,
                    row_top_mm - label_cap_mm,
                    LABEL_SIZE_PT,
                    &self.regular_font,
                    InvoicePdfColor::Muted,
                );
                let first_value_baseline_mm =
                    row_top_mm - label_cap_mm - LABEL_VALUE_GAP_MM - value_cap_mm;
                for (line_index, line) in lines.iter().enumerate() {
                    append_invoice_pdf_text_line(
                        &mut self.page_ops,
                        line,
                        text_x_mm,
                        first_value_baseline_mm - line_index as f32 * value_line_height_mm,
                        VALUE_SIZE_PT,
                        &self.bold_font,
                        InvoicePdfColor::Body,
                    );
                }
            }
            row_top_mm -= row_height_mm + ROW_GAP_MM;
        }
        self.y_mm = card_bottom_mm;
        self.spacer(5.5);
    }

    pub fn table_row(
        &mut self,
        cells: &[(&str, f32, InvoicePdfCellAlign)],
        bold: bool,
        header: bool,
        emphasized: bool,
    ) {
        self.draw_table_row(cells, bold, header, emphasized, true, false);
    }

    pub fn position_row(&mut self, cells: &[(&str, f32, InvoicePdfCellAlign)]) {
        self.draw_table_row(cells, false, false, false, true, true);
    }

    pub fn draw_table_row(
        &mut self,
        cells: &[(&str, f32, InvoicePdfCellAlign)],
        bold: bool,
        header: bool,
        emphasized: bool,
        allow_repeat_header: bool,
        bold_last_column: bool,
    ) {
        if cells.is_empty() {
            return;
        }
        let total_width_mm: f32 = cells.iter().map(|(_, width_mm, _)| width_mm).sum();
        let width_scale = if total_width_mm > 0.0 {
            INVOICE_PDF_CONTENT_WIDTH_MM / total_width_mm
        } else {
            1.0
        };
        let normalized = cells
            .iter()
            .map(|(text, width_mm, align)| (*text, width_mm * width_scale, *align))
            .collect::<Vec<_>>();
        let font_size_pt = if header {
            6.9
        } else if emphasized {
            9.8
        } else if bold {
            8.9
        } else {
            8.8
        };
        let line_height_mm = invoice_pdf_line_height_mm(font_size_pt, 1.32);
        let cap_mm = self.cap_height(font_size_pt, bold);
        let desc_mm = if header {
            0.25
        } else {
            self.descender(font_size_pt, bold)
        };
        let col_count = normalized.len();
        let wrapped = normalized
            .iter()
            .enumerate()
            .map(|(idx, (text, width_mm, _))| {
                let cell_bold = bold || (bold_last_column && idx + 1 == col_count);
                let text = if header {
                    text.to_uppercase()
                } else {
                    (*text).to_string()
                };
                let inner_width_mm = (width_mm - INVOICE_PDF_CELL_PAD_X_MM * 2.0).max(6.0);
                // A line break in a cell starts a new wrapped paragraph.
                text.lines()
                    .flat_map(|paragraph| {
                        self.wrap_text(paragraph, font_size_pt, inner_width_mm, cell_bold)
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let line_count = wrapped.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let pad_y_mm = if header {
            2.2
        } else if emphasized {
            2.6
        } else {
            2.3
        };
        let top_rule_mm = if emphasized {
            0.45
        } else if header && self.use_onest {
            0.35
        } else {
            0.0
        };
        let bottom_rule_mm = if header {
            0.35
        } else if emphasized {
            0.45
        } else {
            0.18
        };
        let text_block_mm =
            (line_count.saturating_sub(1) as f32) * line_height_mm + cap_mm + desc_mm;
        let row_height_mm = top_rule_mm + pad_y_mm + text_block_mm + pad_y_mm + bottom_rule_mm;

        let broke_page = self.ensure_space(row_height_mm + 0.4);
        if broke_page
            && !header
            && allow_repeat_header
            && !self.is_probe
            && let Some(repeat) = self.active_table_header.clone()
        {
            let repeat_refs = repeat
                .iter()
                .map(|(text, width, align)| (text.as_str(), *width, *align))
                .collect::<Vec<_>>();
            self.draw_table_row(&repeat_refs, true, true, false, false, false);
        }

        let row_top_mm = self.y_mm;
        let row_bottom_mm = row_top_mm - row_height_mm;
        if emphasized {
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                INVOICE_PDF_LEFT_MARGIN_MM,
                row_top_mm - top_rule_mm,
                INVOICE_PDF_CONTENT_WIDTH_MM,
                top_rule_mm,
                invoice_pdf_color(InvoicePdfColor::Body),
            );
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                INVOICE_PDF_LEFT_MARGIN_MM,
                row_bottom_mm,
                INVOICE_PDF_CONTENT_WIDTH_MM,
                bottom_rule_mm,
                invoice_pdf_color(InvoicePdfColor::Body),
            );
        } else {
            if header && self.use_onest {
                // Munich DIN 5008 open header: crisp ink top and bottom rules, zero box fill.
                append_invoice_pdf_filled_rect(
                    &mut self.page_ops,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    row_top_mm - top_rule_mm,
                    INVOICE_PDF_CONTENT_WIDTH_MM,
                    top_rule_mm,
                    invoice_pdf_color(InvoicePdfColor::Body),
                );
            } else if header {
                append_invoice_pdf_filled_rect(
                    &mut self.page_ops,
                    INVOICE_PDF_LEFT_MARGIN_MM,
                    row_bottom_mm,
                    INVOICE_PDF_CONTENT_WIDTH_MM,
                    row_height_mm,
                    Color::Rgb(Rgb::new(0.955, 0.957, 0.961, None)),
                );
            }
            append_invoice_pdf_filled_rect(
                &mut self.page_ops,
                INVOICE_PDF_LEFT_MARGIN_MM,
                row_bottom_mm,
                INVOICE_PDF_CONTENT_WIDTH_MM,
                bottom_rule_mm,
                if header {
                    invoice_pdf_color(InvoicePdfColor::Body)
                } else {
                    Color::Rgb(Rgb::new(0.89, 0.90, 0.92, None))
                },
            );
        }
        let first_baseline_mm = row_top_mm - top_rule_mm - pad_y_mm - cap_mm;
        let mut x_mm = INVOICE_PDF_LEFT_MARGIN_MM;
        for (idx, ((_, width_mm, align), lines)) in
            normalized.iter().zip(wrapped.iter()).enumerate()
        {
            let cell_bold = bold || (bold_last_column && idx + 1 == col_count);
            let font = if cell_bold {
                &self.bold_font
            } else {
                &self.regular_font
            };
            let pad_left = if idx == 0 && self.use_onest {
                0.0
            } else {
                INVOICE_PDF_CELL_PAD_X_MM
            };
            let pad_right = if idx + 1 == col_count && self.use_onest {
                0.0
            } else {
                INVOICE_PDF_CELL_PAD_X_MM
            };
            for (line_index, line) in lines.iter().enumerate() {
                let text_x_mm = match align {
                    InvoicePdfCellAlign::Left => x_mm + pad_left,
                    InvoicePdfCellAlign::Right => (x_mm + width_mm
                        - pad_right
                        - self.text_width(line, font_size_pt, cell_bold))
                    .max(x_mm + pad_left),
                };
                append_invoice_pdf_text_line(
                    &mut self.page_ops,
                    line,
                    text_x_mm,
                    first_baseline_mm - line_index as f32 * line_height_mm,
                    font_size_pt,
                    font,
                    if header {
                        InvoicePdfColor::Muted
                    } else {
                        InvoicePdfColor::Body
                    },
                );
            }
            x_mm += *width_mm;
        }
        self.y_mm = row_bottom_mm;
    }

    pub fn summary_row(&mut self, label: &str, value: &str, bold: bool, emphasized: bool) {
        if !self.use_onest {
            self.table_row(
                &[
                    ("", 74.0, InvoicePdfCellAlign::Left),
                    (label, 66.0, InvoicePdfCellAlign::Right),
                    (value, 34.0, InvoicePdfCellAlign::Right),
                ],
                bold,
                false,
                emphasized,
            );
            return;
        }
        let row = AccountingRow::new(label, value, bold, emphasized);
        if emphasized {
            self.spacer(1.2);
        }
        self.ensure_space(row.height_mm + 0.4);
        self.y_mm = row.draw(
            &mut self.page_ops,
            self.y_mm,
            &self.regular_font,
            &self.bold_font,
        );
    }

    pub fn finish(mut self) -> Vec<PdfPage> {
        self.finish_page();
        let total_pages = self.pages.len();
        let page_label = self.page_label.clone();
        let regular_font = self.regular_font.clone();
        let use_onest = self.use_onest;
        for (index, page) in self.pages.iter_mut().enumerate() {
            let label = invoice_pdf_footer_line(&page_label, index + 1, total_pages);
            let label_w = if use_onest {
                onest_text_width_mm(&label, 7.2, false)
            } else {
                unicode_text_width_mm(&label, 7.2, false)
            };
            let label_x_mm = (INVOICE_PDF_PAGE_WIDTH_MM - INVOICE_PDF_RIGHT_MARGIN_MM - label_w)
                .max(INVOICE_PDF_LEFT_MARGIN_MM);
            append_invoice_pdf_text_line(
                &mut page.ops,
                &label,
                label_x_mm,
                INVOICE_PDF_PAGE_COUNTER_Y_MM,
                7.2,
                &regular_font,
                InvoicePdfColor::Muted,
            );
        }
        self.pages
    }
}
