use chrono::{NaiveDate, Utc};
use gmed_pdf_core::pdf_text::{add_onest_pdf_fonts, pdf_text_save_options, wrap_onest_chars};
use gmed_shared::money::CommercialRounding;
use printpdf::{Color, PdfDocument, PdfWarnMsg, Rgb};
use rust_decimal::Decimal;

use super::pdf_labels_and_format::*;
use super::pdf_layout::*;
use super::types as document;
use super::types::{
    InvoicePdfAgency, InvoicePdfCellAlign, InvoicePdfColor, InvoicePdfContext, InvoicePdfLayout,
};

/// The agency's name and address on one line, printed small above the
/// recipient like the return address of a letter.
pub fn invoice_pdf_sender_line(agency: &InvoicePdfAgency) -> String {
    let mut parts = vec![agency.name.trim().to_string()];
    if let Some(address) = agency.address.as_deref() {
        parts.extend(
            address
                .replace('\r', "\n")
                .split(['\n', ','])
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(ToOwned::to_owned),
        );
    }
    parts.join(" · ")
}

/// The service period row: one day as «Leistungsdatum», a range as
/// «Leistungszeitraum», only the end as «bis MM.YYYY»; services still ahead
/// (an advance) as the expected ones.
pub fn format_invoice_pdf_period(
    language: &str,
    first: Option<NaiveDate>,
    last: NaiveDate,
    expected: bool,
) -> (&'static str, String) {
    let period_label = if expected {
        "expected_service_period"
    } else {
        "service_period"
    };
    match first {
        Some(first) if first == last => (
            invoice_pdf_label(
                language,
                if expected {
                    "expected_service_date"
                } else {
                    "service_date"
                },
            ),
            format_invoice_pdf_date(Some(first)),
        ),
        Some(first) => (
            invoice_pdf_label(language, period_label),
            format!(
                "{} – {}",
                format_invoice_pdf_date(Some(first)),
                format_invoice_pdf_date(Some(last))
            ),
        ),
        None => (
            invoice_pdf_label(language, period_label),
            format!(
                "{} {}",
                invoice_pdf_label(language, "period_until"),
                last.format("%m.%Y")
            ),
        ),
    }
}

/// Money received before the invoice, split as the books carry it: the part
/// the invoice takes (at most what was payable after the credited advances),
/// the excess kept as the patient's credit, and what is left to pay.
pub struct ReceivedFigures {
    pub received: document::ReceivedPayment,
    pub applied: Decimal,
    pub overpayment: Decimal,
    pub remaining: Decimal,
}

pub fn invoice_pdf_received_figures(context: &InvoicePdfContext) -> Option<ReceivedFigures> {
    let received = context.received_payment?;
    // Payable after the credited advances and the advance rests set off at
    // the release (fix-103).
    let payable = invoice_pdf_payable_after_advances(context).round_cents();
    let applied = received.amount.min(payable).max(Decimal::ZERO);
    Some(ReceivedFigures {
        received,
        applied,
        overpayment: (received.amount - applied).max(Decimal::ZERO),
        remaining: payable - applied,
    })
}

/// The text the e-invoice carries for money received before the invoice
/// (§ 14 Abs. 4 Nr. 6 UStG: its day), as the PDF prints it: the day, the
/// amount the invoice takes and an excess kept as credit.
pub fn einvoice_received_note(
    received: document::ReceivedPayment,
    applied: Decimal,
    currency: &str,
) -> String {
    let money = |value: Decimal| format_invoice_pdf_money(&value.to_string(), currency);
    let mut note = format!(
        "{} {}: {}",
        invoice_pdf_label("de", "payment_received_on"),
        format_invoice_pdf_date(Some(received.received_on)),
        money(received.amount)
    );
    let overpayment = (received.amount - applied).max(Decimal::ZERO);
    if overpayment > Decimal::ZERO {
        note.push_str(&format!(
            "; {} {}; {} {}",
            invoice_pdf_label("de", "received_applied"),
            money(applied),
            invoice_pdf_label("de", "overpayment"),
            money(overpayment)
        ));
    }
    note
}

/// What the invoice asks after its credited advances and the advance rests
/// set off at its release.
pub fn invoice_pdf_payable_after_advances(context: &InvoicePdfContext) -> Decimal {
    let gross = Decimal::from_str_exact(context.total_gross.trim()).unwrap_or(Decimal::ZERO);
    let prepayment =
        Decimal::from_str_exact(context.prepayment_applied_amount.trim()).unwrap_or(Decimal::ZERO);
    let rests: Decimal = context.advance_rests.iter().map(|rest| rest.amount).sum();
    (gross - prepayment - rests).max(Decimal::ZERO)
}

/// One summary row per advance rest set off at the release:
/// "Restbetrag Anzahlung −87,77 €".
pub fn render_invoice_pdf_advance_rests(
    layout: &mut InvoicePdfLayout,
    context: &InvoicePdfContext,
) {
    let language = context.language.as_str();
    // The advance is named in the deduction table above; the label stays on
    // one line of the summary column.
    for rest in &context.advance_rests {
        layout.summary_row(
            invoice_pdf_label(language, "advance_rest_set_off"),
            &format_invoice_pdf_deduction(&rest.amount.to_string(), &context.currency),
            false,
            false,
        );
    }
}

/// The totals of an invoice paid (in part) before it was issued: the invoice
/// amount, the credited advances, the received payment with its day and what
/// is still to pay.
pub fn render_invoice_pdf_received_payment(
    layout: &mut InvoicePdfLayout,
    context: &InvoicePdfContext,
    total_gross: &str,
) {
    let language = context.language.as_str();
    let Some(figures) = invoice_pdf_received_figures(context) else {
        return;
    };
    let received = figures.received;
    layout.summary_row(
        invoice_pdf_label(language, "invoice_amount"),
        total_gross,
        true,
        false,
    );
    if !invoice_pdf_amount_is_zero(&context.prepayment_applied_amount) {
        layout.summary_row(
            invoice_pdf_label(language, "prepayment_applied"),
            &format_invoice_pdf_deduction(&context.prepayment_applied_amount, &context.currency),
            false,
            false,
        );
    }
    render_invoice_pdf_advance_rests(layout, context);
    layout.summary_row(
        &format!(
            "{} {}",
            invoice_pdf_label(language, "payment_received_on"),
            format_invoice_pdf_date(Some(received.received_on))
        ),
        &format_invoice_pdf_deduction(&figures.applied.to_string(), &context.currency),
        false,
        false,
    );
    layout.summary_row(
        invoice_pdf_label(language, "amount_payable"),
        &format_invoice_pdf_money(&figures.remaining.to_string(), &context.currency),
        true,
        true,
    );
    // More received than the invoice asks (QA verify2 B-1): the invoice takes
    // its amount, the excess stays as the patient's credit.
    if figures.overpayment > Decimal::ZERO {
        layout.summary_row(
            invoice_pdf_label(language, "overpayment"),
            &format_invoice_pdf_money(&figures.overpayment.to_string(), &context.currency),
            false,
            false,
        );
    }
}

pub fn invoice_pdf_vat_group_label(language: &str, row: &document::VatBreakdownRow) -> String {
    match row.kind {
        document::VatGroupKind::Taxed => format!(
            "{} %",
            format_invoice_pdf_number(language, &row.rate.to_string())
        ),
        document::VatGroupKind::ZeroRated => {
            invoice_pdf_label(language, "vat_group_zero_rated").to_string()
        }
        document::VatGroupKind::Passthrough => {
            invoice_pdf_label(language, "vat_group_passthrough").to_string()
        }
    }
}

/// "Anzahlungsrechnung INV-… vom 28.09.2026".
pub fn invoice_pdf_advance_reference(
    language: &str,
    advance: &document::DeductedAdvance,
) -> String {
    format!(
        "{} {} {} {}",
        invoice_pdf_label(language, "advance_invoice"),
        advance.invoice_number.trim(),
        invoice_pdf_label(language, "dated"),
        format_invoice_pdf_date(Some(advance.issue_date))
    )
}

/// Settlement invoice (§ 14 Abs. 5 Satz 2 UStG): below the totals per rate,
/// every credited advance invoice with its number and date and the net, VAT
/// and gross it credits per rate, then what remains of the invoice. The rows
/// share the columns of the VAT breakdown above.
pub fn render_invoice_pdf_deducted_advances(
    layout: &mut InvoicePdfLayout,
    context: &InvoicePdfContext,
) {
    if context.deducted_advances.is_empty() {
        return;
    }
    fn amount_row(
        layout: &mut InvoicePdfLayout,
        currency: &str,
        label: &str,
        (net, vat, gross): (Decimal, Decimal, Decimal),
        bold: bool,
    ) {
        let money = |value: Decimal| format_invoice_pdf_money(&value.to_string(), currency);
        let (net, vat, gross) = (money(net), money(vat), money(gross));
        layout.table_row(
            &[
                (label, 72.0, InvoicePdfCellAlign::Left),
                (&net, 34.0, InvoicePdfCellAlign::Right),
                (&vat, 34.0, InvoicePdfCellAlign::Right),
                (&gross, 34.0, InvoicePdfCellAlign::Right),
            ],
            bold,
            false,
            false,
        );
    }

    let language = context.language.as_str();
    let currency = context.currency.as_str();
    layout.spacer(3.0);
    layout.table_row(
        &[
            (
                invoice_pdf_label(language, "advances_heading"),
                72.0,
                InvoicePdfCellAlign::Left,
            ),
            (
                invoice_pdf_label(language, "column_net"),
                34.0,
                InvoicePdfCellAlign::Right,
            ),
            (
                invoice_pdf_label(language, "column_vat"),
                34.0,
                InvoicePdfCellAlign::Right,
            ),
            (
                invoice_pdf_label(language, "column_gross"),
                34.0,
                InvoicePdfCellAlign::Right,
            ),
        ],
        true,
        true,
        false,
    );
    let mut deducted = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
    for advance in &context.deducted_advances {
        let reference = invoice_pdf_advance_reference(language, advance);
        layout.table_row(
            &[(reference.as_str(), 174.0, InvoicePdfCellAlign::Left)],
            false,
            false,
            false,
        );
        for row in &advance.rows {
            amount_row(
                layout,
                currency,
                invoice_pdf_vat_group_label(language, row).as_str(),
                (-row.net, -row.vat, -row.gross),
                false,
            );
            deducted.0 += row.net;
            deducted.1 += row.vat;
            deducted.2 += row.gross;
        }
    }
    if context.deducted_advances.len() > 1 {
        amount_row(
            layout,
            currency,
            invoice_pdf_label(language, "advances_total"),
            (-deducted.0, -deducted.1, -deducted.2),
            true,
        );
    }
    let total = |raw: &str| Decimal::from_str_exact(raw.trim()).unwrap_or(Decimal::ZERO);
    amount_row(
        layout,
        currency,
        invoice_pdf_label(language, "remaining_amount"),
        (
            total(&context.total_net) - deducted.0,
            total(&context.total_vat) - deducted.1,
            total(&context.total_gross) - deducted.2,
        ),
        true,
    );
}

/// The invoice date and the due date printed on the invoice. An issued
/// invoice prints its own; a draft the ones its release today would give it
/// (see `release::release_due_date`).
pub fn invoice_pdf_issue_and_due_dates(
    context: &InvoicePdfContext,
) -> (NaiveDate, Option<NaiveDate>) {
    if context.released {
        return (invoice_document_date(context.issued_at), context.due_date);
    }
    let today = invoice_document_date(Utc::now());
    let due_date = context
        .due_date
        .or_else(|| today.checked_add_days(chrono::Days::new(context.payment_term_days)));
    (today, due_date)
}

/// Splits a long URL (no spaces) into lines that fit within `max_width_mm`.
pub fn wrap_invoice_url_lines(url: &str, font_size_pt: f32, max_width_mm: f32) -> Vec<String> {
    wrap_onest_chars(url, font_size_pt, max_width_mm, false)
}

/// Draws the Mollie pay link as a crisply framed 22 mm QR code with caption
/// and wrapped link inside a left column (`x = 18..98 mm`, width `80 mm`)
/// alongside the right-aligned accounting summary (Option A Munich DIN 5008).
/// Returns the bottom y-coordinate reached by the QR block.
pub fn render_invoice_pdf_pay_qr_in_column(
    layout: &mut InvoicePdfLayout,
    language: &str,
    url: &str,
    top_mm: f32,
    column_width_mm: f32,
) -> f32 {
    let Ok(code) = qrcode::QrCode::with_error_correction_level(url.as_bytes(), qrcode::EcLevel::M)
    else {
        return top_mm;
    };
    const QR_BOX_MM: f32 = 22.0;
    const QR_PAD_MM: f32 = 1.1;
    const GAP_MM: f32 = 3.5;
    const TITLE_FONT_PT: f32 = 8.8;
    const HINT_FONT_PT: f32 = 7.6;
    const URL_FONT_PT: f32 = 6.9;
    const HINT_LINE_STEP_MM: f32 = 3.4;
    const URL_LINE_STEP_MM: f32 = 3.1;
    let text_width_mm = (column_width_mm - QR_BOX_MM - GAP_MM).max(36.0);
    let hint_lines = layout.wrap_text(
        invoice_pdf_label(language, "pay_online_hint"),
        HINT_FONT_PT,
        text_width_mm,
        false,
    );
    let url_lines = wrap_invoice_url_lines(url, URL_FONT_PT, text_width_mm);
    let title_cap = layout.cap_height(TITLE_FONT_PT, true);
    let title_baseline = top_mm - 1.2 - title_cap;
    let hint_start_y = title_baseline - 3.8;
    let url_start_y = hint_start_y - (hint_lines.len().max(1) as f32) * HINT_LINE_STEP_MM - 0.8;
    let text_bottom_y =
        url_start_y - (url_lines.len().saturating_sub(1) as f32) * URL_LINE_STEP_MM - 1.5;
    let qr_bottom_y = top_mm - QR_BOX_MM;

    let left_mm = INVOICE_PDF_LEFT_MARGIN_MM;
    let frame = Color::Rgb(Rgb::new(0.84, 0.86, 0.88, None));
    let border = 0.2;
    append_invoice_pdf_filled_rect(
        &mut layout.page_ops,
        left_mm,
        top_mm - border,
        QR_BOX_MM,
        border,
        frame.clone(),
    );
    append_invoice_pdf_filled_rect(
        &mut layout.page_ops,
        left_mm,
        qr_bottom_y,
        QR_BOX_MM,
        border,
        frame.clone(),
    );
    append_invoice_pdf_filled_rect(
        &mut layout.page_ops,
        left_mm,
        qr_bottom_y,
        border,
        QR_BOX_MM,
        frame.clone(),
    );
    append_invoice_pdf_filled_rect(
        &mut layout.page_ops,
        left_mm + QR_BOX_MM - border,
        qr_bottom_y,
        border,
        QR_BOX_MM,
        frame,
    );

    // The quiet zone scanners need: 2 modules each side inside the framed box.
    let inner_mm = QR_BOX_MM - QR_PAD_MM * 2.0;
    let modules = code.width();
    let module_mm = inner_mm / (modules as f32 + 4.0);
    let dark = Color::Rgb(Rgb::new(0.05, 0.06, 0.07, None));
    for (index, color) in code.to_colors().into_iter().enumerate() {
        if color != qrcode::Color::Dark {
            continue;
        }
        let column = (index % modules) as f32 + 2.0;
        let row = (index / modules) as f32 + 2.0;
        append_invoice_pdf_filled_rect(
            &mut layout.page_ops,
            left_mm + QR_PAD_MM + column * module_mm,
            top_mm - QR_PAD_MM - (row + 1.0) * module_mm,
            module_mm,
            module_mm,
            dark.clone(),
        );
    }

    let text_left_mm = left_mm + QR_BOX_MM + GAP_MM;
    let regular = layout.regular_font.clone();
    let bold = layout.bold_font.clone();
    append_invoice_pdf_text_line(
        &mut layout.page_ops,
        invoice_pdf_label(language, "pay_online"),
        text_left_mm,
        title_baseline,
        TITLE_FONT_PT,
        &bold,
        InvoicePdfColor::Body,
    );
    for (index, line) in hint_lines.iter().enumerate() {
        append_invoice_pdf_text_line(
            &mut layout.page_ops,
            line,
            text_left_mm,
            hint_start_y - (index as f32) * HINT_LINE_STEP_MM,
            HINT_FONT_PT,
            &regular,
            InvoicePdfColor::Muted,
        );
    }
    for (index, line) in url_lines.iter().enumerate() {
        append_invoice_pdf_text_line(
            &mut layout.page_ops,
            line,
            text_left_mm,
            url_start_y - (index as f32) * URL_LINE_STEP_MM,
            URL_FONT_PT,
            &regular,
            InvoicePdfColor::Muted,
        );
    }
    qr_bottom_y.min(text_bottom_y)
}

/// Width of «Datum» in the positions table: `dd.mm.yyyy` and `dd.mm.yyyy –` on one line.
pub const INVOICE_PDF_DATE_COLUMN_MM: f32 = 22.0;

/// The VAT summary per rate, the credited advances and the amount to pay.
pub fn render_invoice_pdf_totals(layout: &mut InvoicePdfLayout, context: &InvoicePdfContext) {
    let language = context.language.as_str();
    // Net, VAT and gross per rate (§ 14 Abs. 4 Nr. 7 und 8 UStG).
    let breakdown = document::vat_breakdown(&context.line_items);
    if !breakdown.is_empty() {
        layout.table_row(
            &[
                (
                    invoice_pdf_label(language, "item_vat_rate"),
                    72.0,
                    InvoicePdfCellAlign::Left,
                ),
                (
                    invoice_pdf_label(language, "column_net"),
                    34.0,
                    InvoicePdfCellAlign::Right,
                ),
                (
                    invoice_pdf_label(language, "column_vat"),
                    34.0,
                    InvoicePdfCellAlign::Right,
                ),
                (
                    invoice_pdf_label(language, "column_gross"),
                    34.0,
                    InvoicePdfCellAlign::Right,
                ),
            ],
            true,
            true,
            false,
        );
        for row in &breakdown {
            let label = invoice_pdf_vat_group_label(language, row);
            let net = format_invoice_pdf_money(&row.net.to_string(), &context.currency);
            let vat = format_invoice_pdf_money(&row.vat.to_string(), &context.currency);
            let gross = format_invoice_pdf_money(&row.gross.to_string(), &context.currency);
            layout.table_row(
                &[
                    (&label, 72.0, InvoicePdfCellAlign::Left),
                    (&net, 34.0, InvoicePdfCellAlign::Right),
                    (&vat, 34.0, InvoicePdfCellAlign::Right),
                    (&gross, 34.0, InvoicePdfCellAlign::Right),
                ],
                false,
                false,
                false,
            );
        }
    }
    let total_net = format_invoice_pdf_money(&context.total_net, &context.currency);
    let total_vat = format_invoice_pdf_money(&context.total_vat, &context.currency);
    let total_gross = format_invoice_pdf_money(&context.total_gross, &context.currency);
    layout.table_row(
        &[
            (
                invoice_pdf_label(language, "vat_total_row"),
                72.0,
                InvoicePdfCellAlign::Left,
            ),
            (&total_net, 34.0, InvoicePdfCellAlign::Right),
            (&total_vat, 34.0, InvoicePdfCellAlign::Right),
            (&total_gross, 34.0, InvoicePdfCellAlign::Right),
        ],
        true,
        false,
        false,
    );
    render_invoice_pdf_deducted_advances(layout, context);
    layout.spacer(4.0);

    // Side-by-side Option A closing band: framed payment QR on the left
    // (x = 18..98 mm) and compact accounting summary on the right (x = 104..192 mm).
    // Reserve space for the QR box upfront if the closing band itself would
    // otherwise cross a page boundary (e.g. a very long settlement advance list).
    if context.pay_link_url.is_some() {
        layout.ensure_space(32.0);
    }
    let page_before_summary = layout.pages.len();
    let summary_band_top = layout.y_mm;

    // Credited advances reduce what is still to pay (§ 14 Abs. 5 UStG), so
    // the document shows them for the arithmetic to add up. Payments and
    // credit notes recorded later are not part of the issued invoice; money
    // received before the release is (owner 2026-11-17).
    if context.received_payment.is_some() {
        render_invoice_pdf_received_payment(layout, context, &total_gross);
    } else if invoice_pdf_amount_is_zero(&context.prepayment_applied_amount)
        && context.advance_rests.is_empty()
    {
        layout.summary_row(
            invoice_pdf_label(language, "invoice_amount"),
            &total_gross,
            true,
            true,
        );
    } else {
        layout.summary_row(
            invoice_pdf_label(language, "invoice_amount"),
            &total_gross,
            true,
            false,
        );
        if !invoice_pdf_amount_is_zero(&context.prepayment_applied_amount) {
            layout.summary_row(
                invoice_pdf_label(language, "prepayment_applied"),
                &format_invoice_pdf_deduction(
                    &context.prepayment_applied_amount,
                    &context.currency,
                ),
                false,
                false,
            );
        }
        // The paid advance money no VAT category took is set off as a
        // payment: one amount to pay (owner 2026-11-17).
        render_invoice_pdf_advance_rests(layout, context);
        layout.summary_row(
            invoice_pdf_label(
                language,
                if context.deducted_advances.is_empty() {
                    "amount_payable"
                } else {
                    "remaining_payable"
                },
            ),
            &format_invoice_pdf_money(
                &invoice_pdf_payable_after_advances(context).to_string(),
                &context.currency,
            ),
            true,
            true,
        );
    }

    if let Some(url) = context.pay_link_url.as_deref() {
        let qr_top = if layout.pages.len() == page_before_summary {
            summary_band_top
        } else {
            INVOICE_PDF_PAGE_HEIGHT_MM - INVOICE_PDF_TOP_MARGIN_MM
        };
        let qr_bottom = render_invoice_pdf_pay_qr_in_column(layout, language, url, qr_top, 80.0);
        layout.y_mm = layout.y_mm.min(qr_bottom);
    }
}

pub fn build_invoice_pdf(context: &InvoicePdfContext) -> Result<Vec<u8>, &'static str> {
    let language = context.language.as_str();
    // A draft has no number and no invoice date yet: it is printed as a
    // marked preview, never as an invoice.
    let document_number = if context.released {
        context.invoice_number.clone()
    } else {
        invoice_pdf_label(language, "draft_number").to_uppercase()
    };
    let mut document = PdfDocument::new(&document_number);
    let (regular_handle, bold_handle) = add_onest_pdf_fonts(&mut document)?;

    let patient_line = match context
        .patient_title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(title) => format!("{title} {}", context.patient_name),
        None => context.patient_name.clone(),
    };

    let mut layout = InvoicePdfLayout::new_onest(
        document_number.clone(),
        invoice_pdf_brand(&context.agency),
        invoice_pdf_label(language, "page_label").to_string(),
        regular_handle,
        bold_handle,
    );

    let recipient_name = if context.recipient.name.trim().is_empty() {
        patient_line.clone()
    } else {
        context.recipient.name.clone()
    };
    let recipient_lines = context.recipient.address_lines();
    let recipient_vat_id = context
        .recipient
        .vat_id
        .as_deref()
        .map(|vat_id| format!("{}: {vat_id}", invoice_pdf_label(language, "vat_id")));

    // Rechnungsdatum and Zahlbar bis are two rows (owner 2026-11-16). A
    // draft previews the dates a release today would give it; the draft
    // notice and number mark it as not issued.
    let (issue_date, due_date) = invoice_pdf_issue_and_due_dates(context);
    let mut meta_cells = vec![
        (
            invoice_pdf_label(language, "invoice_number"),
            document_number.clone(),
        ),
        (
            invoice_pdf_label(language, "issued_on"),
            format_invoice_pdf_date(Some(issue_date)),
        ),
    ];
    // An old invoice without a due date prints no empty row.
    if let Some(due_date) = due_date {
        meta_cells.push((
            invoice_pdf_label(language, "due_date"),
            format_invoice_pdf_date(Some(due_date)),
        ));
    }
    // § 14 Abs. 4 Nr. 6 UStG: never without the time of supply. An advance
    // invoice is titled as a prepayment request already.
    let settlement = context.invoice_type != "advance";
    let not_rendered = if settlement {
        context.services_not_rendered
    } else {
        document::ServicesNotRendered::None
    };
    if not_rendered == document::ServicesNotRendered::All {
        // No service is rendered: the invoice says so and claims no date
        // (UStAE 14.5 Abs. 17), whatever appointments are planned.
        meta_cells.push((
            invoice_pdf_label(language, "service_date"),
            invoice_pdf_label(language, "service_not_rendered").to_string(),
        ));
        // When these services are expected: the period staff set, else the
        // order's planned one (owner 2026-11-17).
        if let Some(stated) = context.stated_service_period {
            meta_cells.push(format_invoice_pdf_period(
                language,
                stated.from,
                stated.to,
                true,
            ));
        } else if let Some((first, last)) = context.expected_service_period {
            meta_cells.push(format_invoice_pdf_period(language, Some(first), last, true));
        }
    } else {
        if let Some(stated) = context.stated_service_period {
            meta_cells.push(format_invoice_pdf_period(
                language,
                stated.from,
                stated.to,
                !settlement,
            ));
        } else if let Some(period) = context.service_period {
            meta_cells.push(format_invoice_pdf_period(
                language,
                Some(period.0),
                period.1,
                !settlement,
            ));
        } else if settlement {
            // Without dated services the service date is the invoice date
            // (QA D-11).
            meta_cells.push((
                invoice_pdf_label(language, "service_date"),
                invoice_pdf_label(language, "service_date_is_invoice_date").to_string(),
            ));
        }
        // Rendered and planned services on one invoice: the date above is
        // the one of the rendered services, the others are named here.
        if not_rendered == document::ServicesNotRendered::Some {
            meta_cells.push((
                invoice_pdf_label(language, "service_remaining"),
                invoice_pdf_label(language, "service_not_rendered").to_string(),
            ));
        }
    }
    // Money that arrived before the invoice (owner 2026-11-17): its day, and
    // its amount when something is left to pay; nothing left, no due date.
    if let Some(ReceivedFigures {
        received,
        remaining,
        overpayment,
        ..
    }) = invoice_pdf_received_figures(context)
    {
        let day = format_invoice_pdf_date(Some(received.received_on));
        meta_cells.push((
            invoice_pdf_label(language, "payment_received_on"),
            if remaining > Decimal::ZERO || overpayment > Decimal::ZERO {
                format!(
                    "{day} · {}",
                    format_invoice_pdf_money(&received.amount.to_string(), &context.currency)
                )
            } else {
                day
            },
        ));
        if remaining.is_zero() {
            let due_label = invoice_pdf_label(language, "due_date");
            meta_cells.retain(|(label, _)| *label != due_label);
            meta_cells.push((
                invoice_pdf_label(language, "payment_status"),
                invoice_pdf_label(language, "already_paid").to_string(),
            ));
        }
    }
    // Addressed to someone other than the contracting party (e.g. a
    // Kostenübernehmer): the invoice still names the Leistungsempfänger.
    if let Some(service_recipient) = context
        .recipient
        .service_recipient_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        meta_cells.push((
            invoice_pdf_label(language, "service_recipient"),
            service_recipient.to_string(),
        ));
    }
    // Under Leistungsempfänger the same name a second time says nothing.
    if context.patient_id.is_some() {
        if !context.patient_name.is_empty()
            && context.recipient.service_recipient_name.as_deref()
                != Some(context.patient_name.as_str())
        {
            meta_cells.push((invoice_pdf_label(language, "patient_name"), patient_line));
        }
        if !context.patient_pid.is_empty() {
            meta_cells.push((
                invoice_pdf_label(language, "patient_id"),
                context.patient_pid.clone(),
            ));
        }
    }
    if let Some(buyer_reference) = context
        .recipient
        .buyer_reference
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let label = match language {
            "uk" => "Референс покупця",
            "ru" => "Референс покупателя",
            "en" => "Buyer reference",
            _ => "Leitweg-ID / Referenz",
        };
        meta_cells.push((label, buyer_reference.to_string()));
    }
    // The order number is internal and is not printed (owner 2026-12-13).
    if let Some(quote_number) = context.quote_number.as_deref() {
        meta_cells.push((
            invoice_pdf_label(language, "quote_number"),
            quote_number.to_string(),
        ));
    }
    // The issuer's tax registration (a mandatory invoice item) and the bank
    // details are printed in the footer of every page (client 2026-12-01);
    // the e-invoice XML carries them from the same settings.
    layout.set_footer_side_lines(invoice_pdf_footer_side_lines(language, &context.agency));
    layout.din5008_header(
        &invoice_pdf_sender_line(&context.agency),
        invoice_pdf_label(language, "recipient_heading"),
        &recipient_name,
        &recipient_lines,
        recipient_vat_id.as_deref(),
        &meta_cells,
    );

    // Munich DIN 5008 Option A left-aligned editorial document title block.
    if let Some(type_label) = invoice_pdf_type_label(language, &context.invoice_type) {
        layout.text_block(
            &type_label.to_uppercase(),
            7.8,
            true,
            0.0,
            InvoicePdfColor::Muted,
            0.0,
            1.2,
        );
    }
    layout.text_block(
        invoice_pdf_label(language, "invoice_title"),
        19.5,
        true,
        0.0,
        InvoicePdfColor::Body,
        0.0,
        1.2,
    );
    if !context.released {
        layout.text_block(
            invoice_pdf_label(language, "draft_notice"),
            9.0,
            true,
            0.0,
            InvoicePdfColor::Primary,
            0.4,
            1.6,
        );
    }

    layout.text_block(
        invoice_pdf_label(language, "items_heading"),
        9.8,
        true,
        0.0,
        InvoicePdfColor::Body,
        2.2,
        0.8,
    );
    layout.text_block(
        invoice_pdf_label(language, "items_intro"),
        8.9,
        false,
        0.0,
        InvoicePdfColor::Muted,
        0.0,
        2.8,
    );

    if context.line_items.is_empty() {
        layout.text_block(
            invoice_pdf_label(language, "no_items"),
            10.0,
            false,
            0.0,
            InvoicePdfColor::Muted,
            0.0,
            4.0,
        );
    } else {
        // «Datum» leads the table when a position has its day (owner
        // 2026-11-28); an invoice of undated positions (an advance) keeps
        // the table without it.
        let dated = context
            .line_items
            .iter()
            .any(|item| item.service_day.is_some());
        // Balanced column widths summing to 174 mm so neither German nor
        // Russian headers or quantities with units collide or overflow.
        let (description_width, quantity_width, vat_width) = if dated {
            (57.0, 18.0, 21.0)
        } else {
            (78.0, 20.0, 20.0)
        };
        let mut header = Vec::with_capacity(6);
        if dated {
            header.push((
                invoice_pdf_label(language, "item_date"),
                INVOICE_PDF_DATE_COLUMN_MM,
                InvoicePdfCellAlign::Left,
            ));
        }
        header.extend([
            (
                invoice_pdf_label(language, "item_description"),
                description_width,
                InvoicePdfCellAlign::Left,
            ),
            (
                invoice_pdf_label(language, "item_quantity"),
                quantity_width,
                InvoicePdfCellAlign::Right,
            ),
            (
                invoice_pdf_label(language, "item_unit_price"),
                27.0,
                InvoicePdfCellAlign::Right,
            ),
            (
                invoice_pdf_label(language, "item_vat_rate"),
                vat_width,
                InvoicePdfCellAlign::Right,
            ),
            (
                invoice_pdf_label(language, "item_total"),
                29.0,
                InvoicePdfCellAlign::Right,
            ),
        ]);
        layout.table_row(&header, true, true, false);
        layout.set_active_table_header(&header);
        for item in &context.line_items {
            let mut description = item.description.trim().to_string();
            if item.is_cost_passthrough {
                description.push_str(" · ");
                description.push_str(invoice_pdf_label(language, "cost_passthrough"));
            }
            // The remark starts its own line inside the description cell.
            if let Some(comment) = &item.comment {
                description.push('\n');
                description.push_str(comment);
            }
            let quantity = if item.quantity.trim().is_empty() {
                "1".to_string()
            } else {
                format_invoice_pdf_number(language, &item.quantity)
            };
            let quantity = match &item.unit {
                Some(unit) => format!("{quantity} {unit}"),
                None => quantity,
            };
            let quantity = quantity.as_str();
            let vat_rate = if item.vat_rate.trim().is_empty() {
                "—".to_string()
            } else {
                format!("{}%", format_invoice_pdf_number(language, &item.vat_rate))
            };
            let unit_price = format_invoice_pdf_money(&item.unit_price, &context.currency);
            let total = format_invoice_pdf_money(&item.line_gross, &context.currency);
            // A period breaks after its dash to stay in the narrow column.
            let service_day = item
                .service_day
                .map(|days| days.label_de().replacen('–', "–\n", 1))
                .unwrap_or_default();
            let mut cells = Vec::with_capacity(6);
            if dated {
                cells.push((
                    service_day.as_str(),
                    INVOICE_PDF_DATE_COLUMN_MM,
                    InvoicePdfCellAlign::Left,
                ));
            }
            cells.extend([
                (
                    description.as_str(),
                    description_width,
                    InvoicePdfCellAlign::Left,
                ),
                (quantity, quantity_width, InvoicePdfCellAlign::Right),
                (unit_price.as_str(), 27.0, InvoicePdfCellAlign::Right),
                (vat_rate.as_str(), vat_width, InvoicePdfCellAlign::Right),
                (total.as_str(), 29.0, InvoicePdfCellAlign::Right),
            ]);
            layout.position_row(&cells);
            // The discount on its own line under the position: the price
            // above is the list price, the total after the discount.
            if let Some(discount) = item.discount {
                let text = invoice_pdf_discount_text(language, discount, &context.currency);
                let mut cells = Vec::with_capacity(6);
                if dated {
                    cells.push(("", INVOICE_PDF_DATE_COLUMN_MM, InvoicePdfCellAlign::Left));
                }
                cells.extend([
                    (text.as_str(), description_width, InvoicePdfCellAlign::Left),
                    ("", quantity_width, InvoicePdfCellAlign::Right),
                    ("", 27.0, InvoicePdfCellAlign::Right),
                    ("", vat_width, InvoicePdfCellAlign::Right),
                    ("", 29.0, InvoicePdfCellAlign::Right),
                ]);
                layout.position_row(&cells);
            }
        }
        layout.clear_active_table_header();
        layout.spacer(5.5);
    }

    // The VAT summary and the amount to pay stay on one page: a total alone
    // on the next page reads as a separate document (QA 2026-12-08 T5-22).
    let totals_height = layout.measured_height(|probe| render_invoice_pdf_totals(probe, context));
    layout.keep_together(totals_height);
    render_invoice_pdf_totals(&mut layout, context);

    if let Some(text) =
        previous_interims_text(language, &context.previous_interims, &context.currency)
    {
        layout.text_block(&text, 8.5, false, 0.0, InvoicePdfColor::Muted, 3.5, 0.0);
    }
    if !context.advance_cover_numbers.is_empty() {
        let numbers = context.advance_cover_numbers.join(", ");
        let text = match language {
            "ru" => format!("Внесённый аванс ({numbers}) засчитывается в заключительном счёте."),
            "uk" => format!("Внесений аванс ({numbers}) зараховується в остаточному рахунку."),
            "en" => format!("The advance paid ({numbers}) is set off in the final invoice."),
            _ => format!(
                "Die geleistete Anzahlung ({numbers}) wird mit der Schlussrechnung verrechnet."
            ),
        };
        layout.text_block(&text, 8.5, false, 0.0, InvoicePdfColor::Muted, 3.5, 0.0);
    }

    if let Some(reason) = document::zero_rate_exemption_note(&context.line_items) {
        layout.text_block(
            &format!(
                "{}: {reason}",
                invoice_pdf_label(language, "vat_exemption_note")
            ),
            8.5,
            false,
            0.0,
            InvoicePdfColor::Muted,
            3.5,
            0.0,
        );
    }

    if let Some(notes) = &context.notes {
        layout.text_block(
            invoice_pdf_label(language, "notes_heading"),
            9.8,
            true,
            0.0,
            InvoicePdfColor::Body,
            4.5,
            1.2,
        );
        layout.text_block(notes, 8.9, false, 0.0, InvoicePdfColor::Muted, 0.0, 0.0);
    }

    layout.text_above_footer(
        invoice_pdf_label(language, "service_date_note"),
        7.8,
        InvoicePdfColor::Muted,
    );

    let mut warnings: Vec<PdfWarnMsg> = Vec::new();
    let save_options = pdf_text_save_options();
    let bytes = document
        .with_pages(layout.finish())
        .save(&save_options, &mut warnings);
    Ok(bytes)
}
