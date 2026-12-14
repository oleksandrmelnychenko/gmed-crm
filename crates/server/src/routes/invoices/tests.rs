use super::{
    INVOICE_PDF_CONTENT_WIDTH_MM, InvoicePdfAgency, InvoicePdfContext, build_invoice_pdf, document,
    invoice_bills_quote, invoice_pdf_filename, invoice_pdf_footer_line, invoice_pdf_text_width_mm,
    wrap_invoice_url_lines,
};
use chrono::{NaiveDate, Utc};
use uuid::Uuid;

#[test]
fn only_an_invoice_with_an_estimate_line_names_the_estimate() {
    let basket = serde_json::json!([
        { "description": "Labor", "source": "final_order_service", "source_order_leistung_id": "00000000-0000-0000-0000-000000000001" },
        { "description": "Taxi", "source": "external_invoice" }
    ]);
    assert!(!invoice_bills_quote("interim", &basket));
    assert!(!invoice_bills_quote("final", &basket));
    assert!(invoice_bills_quote("advance", &basket));
    // An older line without a source still names the estimate.
    assert!(invoice_bills_quote(
        "interim",
        &serde_json::json!([{ "description": "MRT" }, { "description": "Taxi", "source": "external_invoice" }])
    ));
    assert!(invoice_bills_quote(
        "interim",
        &serde_json::json!([{ "description": "MRT", "quote_line_index": 0 }])
    ));
    assert!(invoice_bills_quote(
        "final",
        &serde_json::json!([{ "description": "Schluss", "source": "final_closing" }])
    ));
    // Explicit null estimate keys do not count as billing the estimate.
    assert!(!invoice_bills_quote(
        "interim",
        &serde_json::json!([{
            "description": "Labor",
            "source": "final_order_service",
            "quote_id": null,
            "quote_line_index": null,
            "credited_quote_line_index": null
        }])
    ));
}

fn sample_context() -> InvoicePdfContext {
    InvoicePdfContext {
        currency: "EUR".to_string(),
        invoice_id: Uuid::new_v4(),
        patient_id: Some(Uuid::new_v4()),
        invoice_number: "INV-UNIT-1".to_string(),
        invoice_type: "final".to_string(),
        released: true,
        portal_visible: true,
        hide_amounts_from_patient: false,
        pdf_visible_to_patient: true,
        issued_at: Utc::now(),
        due_date: Some(NaiveDate::from_ymd_opt(2026, 6, 30).unwrap()),
        payment_term_days: 14,
        total_net: "145.00".to_string(),
        total_vat: "0.00".to_string(),
        total_gross: "145.00".to_string(),
        prepayment_applied_amount: "0.00".to_string(),
        deducted_advances: Vec::new(),
        advance_rests: Vec::new(),
        previous_interims: Vec::new(),
        advance_cover_numbers: Vec::new(),
        notes: Some("Оплатить после получения счёта.".to_string()),
        patient_pid: "PT-INV-UNIT".to_string(),
        patient_name: "Макс Мюллер".to_string(),
        patient_title: Some("Dr.".to_string()),
        recipient: document::InvoiceRecipient {
            name: "Dr. Макс Мюллер".to_string(),
            street: Some("Хрещатик 1".to_string()),
            zip: Some("01001".to_string()),
            city: Some("Київ".to_string()),
            country: Some("Україна".to_string()),
            country_code: Some("UA".to_string()),
            email: None,
            is_payer: false,
            ..Default::default()
        },
        service_period: None,
        services_not_rendered: document::ServicesNotRendered::None,
        stated_service_period: None,
        expected_service_period: None,
        received_payment: None,
        quote_number: Some("Q-UNIT-1".to_string()),
        language: "ru".to_string(),
        pay_link_url: None,
        line_items: super::parse_invoice_pdf_line_items(&serde_json::json!([{
            "description": "Медицинская консультация",
            "quantity": "1", "unit_price": "145.00", "vat_rate": "0",
            "is_cost_passthrough": false, "line_gross": "145.00",
            "comment": "За 2 и 3 квартал 2026",
            "notes": "Подробное описание услуги, которое не должно попадать в счёт."
        }])),
        agency: InvoicePdfAgency {
            name: "GMED - Agentur für Patientenbetreuung".to_string(),
            care_of: Some("Heorhii Hudiiev".to_string()),
            address: Some("Albert-Schweitzer-Straße 56\n81735 München".to_string()),
            phone: Some("+49 151 20943768".to_string()),
            email: Some("contact@gmed-health.com".to_string()),
            website: Some("https://gmed-health.com".to_string()),
            bank_holder: Some("GMED".to_string()),
            bank_name: Some("Test Bank".to_string()),
            bank_swift: Some("TESTDEFF".to_string()),
            bank_iban: Some("DE02120300000000202051".to_string()),
            vat_id: None,
            tax_number: Some("143/999/00001".to_string()),
        },
    }
}

fn pdf_text(context: &InvoicePdfContext) -> String {
    let bytes = build_invoice_pdf(context).unwrap();
    pdf_extract::extract_text_from_mem(&bytes).unwrap()
}

/// Owner 2026-11-28: the Mollie pay link goes on the invoice as a QR code
/// with its caption and the link itself; without one nothing is printed.
#[test]
fn the_pay_link_prints_as_qr_code_with_caption_and_link() {
    let mut context = sample_context();
    context.language = "de".to_string();
    let url = format!(
        "https://console-dev.gmed-health.com/pay/{}",
        "ab".repeat(32)
    );
    context.pay_link_url = Some(url.clone());
    let bytes = build_invoice_pdf(&context).unwrap();
    if let Ok(path) = std::env::var("INVOICE_PDF_QR_TEST_OUTPUT") {
        std::fs::write(path, &bytes).unwrap();
    }
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(text.contains("Online bezahlen"), "{text}");
    // Owner 2026-12-13: the formal texts of every invoice.
    assert!(
        text.contains("Für unsere Bemühungen erlauben wir uns zu berechnen:"),
        "{text}"
    );
    let heading = text.find("Positionen").expect("Positionen");
    let intro = text.find("Für unsere Bemühungen").expect("intro");
    assert!(heading < intro, "{text}");
    assert!(
        text.contains(
            "Wenn nicht anders angegeben entspricht das Leistungsdatum dem Rechnungsdatum."
        ),
        "{text}"
    );
    assert!(text.contains("Bankverbindung: GMED · Test Bank"), "{text}");
    assert!(text.contains("QR-Code scannen oder Link öffnen"), "{text}");
    let joined: String = text.split_whitespace().collect();
    assert!(joined.contains(&url), "{text}");
    let max_width = INVOICE_PDF_CONTENT_WIDTH_MM - 29.0;
    for line in wrap_invoice_url_lines(&url, 7.5, max_width) {
        assert!(
            invoice_pdf_text_width_mm(&line, 7.5) <= max_width,
            "line overflows right margin: {line}"
        );
    }
    let long_url = format!(
        "https://console-staging-long-domain.gmed-health.com/pay/{}",
        "ab".repeat(32)
    );
    let wrapped = wrap_invoice_url_lines(&long_url, 7.5, max_width);
    assert!(wrapped.len() >= 2, "{wrapped:?}");
    for line in &wrapped {
        assert!(
            invoice_pdf_text_width_mm(line, 7.5) <= max_width,
            "wrapped line overflows right margin: {line}"
        );
    }

    context.pay_link_url = None;
    assert!(!pdf_text(&context).contains("Online bezahlen"));
}

#[test]
fn a_discounted_position_prints_its_rabatt_line_under_it() {
    let mut context = sample_context();
    context.language = "de".to_string();
    context.total_net = "324.00".to_string();
    context.total_vat = "61.56".to_string();
    context.total_gross = "385.56".to_string();
    context.line_items = super::parse_invoice_pdf_line_items(&serde_json::json!([{
        "description": "Beratungsleistungen",
        "quantity": "2", "unit_price": "180", "vat_rate": "19",
        "discount_percent": "10", "discount_amount": "36",
        "line_net": "324", "line_vat": "61.56", "line_gross": "385.56"
    }]));
    let text = pdf_text(&context);
    assert!(text.contains("Rabatt 10 %: -36,00 € netto"), "{text}");
    // The VAT summary per rate uses the discounted net.
    assert!(text.contains("324,00"), "{text}");
    assert!(text.contains("61,56"), "{text}");
    assert!(text.contains("385,56"), "{text}");
    // A position without a discount has no such line.
    assert!(!pdf_text(&sample_context()).contains("Скидка"));
}

/// QA 2026-12-08, T5-10: the unit typed on a counterparty line was saved
/// and sent in the e-invoice, the PDF printed the bare number.
#[test]
fn a_counterparty_line_prints_its_typed_unit_after_the_quantity() {
    let mut context = sample_context();
    context.language = "de".to_string();
    context.line_items = super::parse_invoice_pdf_line_items(&serde_json::json!([
        {
            "source": "counterparty_manual", "description": "Beratung",
            "quantity": "2.5", "unit": " Std. ", "unit_price": "100", "vat_rate": "19",
            "line_net": "250", "line_vat": "47.5", "line_gross": "297.5"
        },
        {
            "source": "counterparty_manual", "description": "Pauschale ohne Einheit",
            "quantity": "4", "unit_price": "10", "vat_rate": "19",
            "line_net": "40", "line_vat": "7.6", "line_gross": "47.6"
        },
        {
            "description": "Dolmetscherbetreuung", "quantity": "3", "unit": "hour",
            "unit_price": "95", "vat_rate": "19",
            "line_net": "285", "line_vat": "54.15", "line_gross": "339.15"
        }
    ]));
    let text = pdf_text(&context);
    assert!(text.contains("2,5 Std."), "{text}");
    // A line of an estimate keeps its bare quantity: `hour` is a catalogue label.
    assert!(!text.contains("hour"), "{text}");
    let units = context
        .line_items
        .iter()
        .map(|line| line.unit.as_deref())
        .collect::<Vec<_>>();
    assert_eq!(units, [Some("Std."), None, None]);
}

#[test]
fn invoice_footer_includes_current_and_total_pages() {
    assert_eq!(invoice_pdf_footer_line("Page", 2, 5), "Page: 2/5");
}

#[test]
fn every_page_footer_carries_the_bank_details_and_tax_number() {
    // Client 2026-12-01: bank details and the tax number sit in the footer
    // of every page (a walkthrough invoice once printed the IBAN alone on
    // page 2, away from the rest of the payment details).
    let mut context = sample_context();
    context.language = "de".to_string();
    let line = serde_json::json!({
        "description": "Kardiologische Untersuchung", "quantity": "1",
        "unit_price": "100.00", "vat_rate": "0", "is_cost_passthrough": false,
        "line_gross": "100.00"
    });
    for count in 1..=18 {
        context.line_items = super::parse_invoice_pdf_line_items(&serde_json::Value::Array(vec![
                line.clone();
                count
            ]));
        let bytes = build_invoice_pdf(&context).unwrap();
        let pages = pdf_extract::extract_text_from_mem_by_pages(&bytes).unwrap();
        for (index, page) in pages.iter().enumerate() {
            let compact: String = page.split_whitespace().collect();
            assert!(
                compact.contains("IBANDE02120300000000202051")
                    && compact.contains("BICTESTDEFF")
                    && compact.contains("Steuernummer143/999/00001")
                    && compact.contains("GMED·TestBank"),
                "page {} of {count} lines lacks the footer details: {page}",
                index + 1
            );
        }
    }
}

/// QA 2026-12-08 T5-22: «Rechnungsbetrag» went alone onto the next page,
/// away from the VAT summary above it. The totals stay on one page.
#[test]
fn the_amount_to_pay_stays_on_the_page_of_the_vat_summary() {
    let mut context = sample_context();
    context.language = "de".to_string();
    let line = serde_json::json!({
        "description": "Kardiologische Untersuchung", "quantity": "1",
        "unit_price": "100.00", "vat_rate": "0", "is_cost_passthrough": false,
        "line_gross": "100.00"
    });
    for count in 1..=24 {
        context.line_items = super::parse_invoice_pdf_line_items(&serde_json::Value::Array(vec![
                line.clone();
                count
            ]));
        let bytes = build_invoice_pdf(&context).unwrap();
        let pages = pdf_extract::extract_text_from_mem_by_pages(&bytes).unwrap();
        let total_page = pages
            .iter()
            .position(|page| page.contains("Rechnungsbetrag"))
            .unwrap_or_else(|| panic!("{count} lines: no invoice amount: {pages:?}"));
        assert!(
            pages[total_page].contains("Summe"),
            "{count} lines: the invoice amount is apart from the VAT summary: {pages:?}"
        );
    }
}

#[test]
fn invoice_pdf_preserves_cyrillic_text() {
    let mut context = sample_context();

    let bytes = build_invoice_pdf(&context).unwrap();
    // The ZUGFeRD hybrid keeps the rendered pages readable and carries the XML.
    let xml = super::zugferd::build_cii_xml(&super::zugferd::test_sample());
    let hybrid =
        super::zugferd::embed_xml_in_pdf(&bytes, &xml, &context.invoice_number, context.issued_at)
            .unwrap();
    // The XML served for a stored invoice is read back from its document.
    assert_eq!(
        super::zugferd::extract_xml_from_pdf(&hybrid).as_deref(),
        Some(xml.as_str())
    );
    assert_eq!(super::zugferd::extract_xml_from_pdf(&bytes), None);
    // CI runs the official ZUGFeRD validator (PDF/A-3 + EN 16931) over this file.
    if let Ok(dir) = std::env::var("EINVOICE_SAMPLE_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            std::path::Path::new(&dir).join("hybrid-invoice.pdf"),
            &hybrid,
        )
        .unwrap();
    }
    let hybrid_text = pdf_extract::extract_text_from_mem(&hybrid).unwrap();
    assert!(hybrid_text.contains("Медицинская консультация"));
    assert!(hybrid.windows(12).any(|window| window == b"factur-x.xml"));
    let extracted_text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(extracted_text.contains("INV-UNIT-1"));
    assert!(extracted_text.contains("Медицинская консультация"));
    assert!(extracted_text.contains("PT-INV-UNIT"));
    assert!(extracted_text.contains("Макс Мюллер"));
    assert!(extracted_text.contains("Оплатить после получения счёта."));
    // The remark on the position is printed; the internal service note is not.
    assert!(extracted_text.contains("За 2 и 3 квартал 2026"));
    assert!(!extracted_text.contains("Подробное описание услуги"));
    assert!(extracted_text.contains("GMED - Agentur für Patientenbetreuung Heorhii Hudiiev"));
    assert!(extracted_text.contains("contact@gmed-health.com"));
    assert!(extracted_text.contains("DE02120300000000202051"));
    // The issuer's tax number is printed (a VAT ID only when set).
    assert!(extracted_text.contains("Налоговый номер"));
    assert!(extracted_text.contains("143/999/00001"));
    assert!(!extracted_text.contains("USt-IdNr."));
    assert!(extracted_text.contains("145"));
    assert!(extracted_text.contains("145,00 €"));
    assert_eq!(invoice_pdf_filename(&context), "RECHNUNG-INV-UNIT-1.pdf");
    context.quote_number = None;
    let no_order_text = pdf_text(&context);
    assert!(!no_order_text.contains("ORD-UNIT-1"));
    assert!(!no_order_text.contains("Q-UNIT-1"));
    context.currency = "USD".to_string();
    let usd_text = pdf_text(&context);
    assert!(usd_text.contains("145,00 USD"));
    assert!(!usd_text.contains("€"));
    assert!(!extracted_text.contains("Предоплата"));
    // A final invoice with a credited advance: 145 - 45 advance = 100 to pay.
    context.currency = "EUR".to_string();
    context.language = "de".to_string();
    context.prepayment_applied_amount = "45.00".to_string();
    let prepaid_text = pdf_text(&context);
    assert!(prepaid_text.contains("Anzahlungen"));
    assert!(prepaid_text.contains("-45,00 €"));
    assert!(prepaid_text.contains("Zahlbetrag"));
    assert!(prepaid_text.contains("100,00 €"));
    if let Ok(path) = std::env::var("INVOICE_PDF_TEST_OUTPUT") {
        std::fs::write(path, &bytes).unwrap();
    }
}

fn issued_context(invoice_type: &str) -> InvoicePdfContext {
    let mut context = sample_context();
    context.language = "de".to_string();
    context.invoice_type = invoice_type.to_string();
    // 23:30 UTC is already the next day in Berlin.
    context.issued_at = "2026-11-15T23:30:00Z".parse().unwrap();
    context.due_date = Some(NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
    context
}

/// Checks that a metadata label and value appear together on their own row
/// (whether rendered horizontally side-by-side or wrapped across two lines).
fn has_meta_row(text: &str, label: &str, value: &str) -> bool {
    text.contains(&format!("{label} {value}")) || text.contains(&format!("{label}\n{value}"))
}

/// Owner 2026-11-16: every invoice prints its invoice date and the date
/// it is payable by as two separate rows.
#[test]
fn issued_invoices_print_invoice_date_and_payable_by_as_two_rows() {
    for invoice_type in ["advance", "interim", "final"] {
        let text = pdf_text(&issued_context(invoice_type));
        assert!(
            has_meta_row(&text, "Rechnungsdatum", "16.11.2026"),
            "{invoice_type}: {text}"
        );
        assert!(
            has_meta_row(&text, "Zahlbar bis", "30.11.2026"),
            "{invoice_type}: {text}"
        );
        assert!(!text.contains("Fällig am"), "{invoice_type}: {text}");
    }
    // A payer invoice is the same document addressed to the payer.
    let mut payer = issued_context("final");
    payer.recipient.is_payer = true;
    let text = pdf_text(&payer);
    assert!(
        has_meta_row(&text, "Rechnungsdatum", "16.11.2026"),
        "{text}"
    );
    assert!(has_meta_row(&text, "Zahlbar bis", "30.11.2026"), "{text}");
    for (language, issued, due) in [
        ("en", "Invoice date", "Payable by"),
        ("ru", "Дата счёта", "Оплатить до"),
        ("uk", "Дата рахунку", "Сплатити до"),
    ] {
        let mut context = issued_context("final");
        context.language = language.to_string();
        let text = pdf_text(&context);
        assert!(has_meta_row(&text, issued, "16.11.2026"), "{text}");
        assert!(has_meta_row(&text, due, "30.11.2026"), "{text}");
    }
}

/// An old invoice without a due date prints no empty «Zahlbar bis» row.
#[test]
fn invoice_without_due_date_prints_no_payable_by_row() {
    let mut context = issued_context("final");
    context.due_date = None;
    let text = pdf_text(&context);
    assert!(
        has_meta_row(&text, "Rechnungsdatum", "16.11.2026"),
        "{text}"
    );
    assert!(!text.contains("Zahlbar bis"), "{text}");
}

/// A draft previews the dates its release today would give it: today as
/// the invoice date and the prepared due date, else today plus the term.
#[test]
fn draft_preview_shows_todays_invoice_date_and_the_due_date() {
    let mut context = issued_context("final");
    context.released = false;
    context.invoice_number = String::new();
    context.payment_term_days = 10;
    let today = super::invoice_document_date(Utc::now());
    let format = |date: NaiveDate| date.format("%d.%m.%Y").to_string();
    let text = pdf_text(&context);
    assert!(text.contains("ENTWURF – keine gültige Rechnung"), "{text}");
    assert!(
        has_meta_row(&text, "Rechnungsdatum", &format(today)),
        "{text}"
    );
    assert!(has_meta_row(&text, "Zahlbar bis", "30.11.2026"), "{text}");
    context.due_date = None;
    let text = pdf_text(&context);
    let due = today.checked_add_days(chrono::Days::new(10)).unwrap();
    assert!(has_meta_row(&text, "Zahlbar bis", &format(due)), "{text}");
}

/// A draft renders as a marked preview without a number; its dates are
/// the ones a release today would give it.
#[test]
fn draft_preview_is_marked_and_carries_no_number() {
    let mut context = sample_context();
    context.language = "de".to_string();
    context.released = false;
    context.invoice_number = String::new();
    let text = pdf_text(&context);
    assert!(text.contains("ENTWURF – keine gültige Rechnung"), "{text}");
    assert!(has_meta_row(&text, "Rechnungsnummer", "ENTWURF"), "{text}");
    assert!(invoice_pdf_filename(&context).starts_with("RECHNUNG-ENTWURF-"));
    // A draft numbered before numbers moved to release keeps its stored
    // number, but the preview still prints none. (The sample patient ID
    // PT-INV-UNIT is printed, so the check names the invoice number.)
    context.invoice_number = "INV-UNIT-1".to_string();
    let text = pdf_text(&context);
    assert!(has_meta_row(&text, "Rechnungsnummer", "ENTWURF"), "{text}");
    assert!(!text.contains("INV-UNIT-1"), "{text}");
    assert!(invoice_pdf_filename(&context).starts_with("RECHNUNG-ENTWURF-"));
}

/// § 14 Abs. 4 UStG content: recipient with address, service period, VAT
/// per rate with the exemption reason; no settlement status and no birth
/// date on the document.
#[test]
fn invoice_pdf_carries_the_mandatory_invoice_content() {
    let mut context = sample_context();
    context.language = "de".to_string();
    context.recipient = document::InvoiceRecipient {
        name: "Ivan Zahler".to_string(),
        street: Some("Kyivska 5".to_string()),
        zip: Some("01001".to_string()),
        city: Some("Kyiv".to_string()),
        country: Some("Ukraine".to_string()),
        country_code: Some("UA".to_string()),
        email: None,
        is_payer: true,
        ..Default::default()
    };
    context.service_period = Some((
        NaiveDate::from_ymd_opt(2026, 9, 1).unwrap(),
        NaiveDate::from_ymd_opt(2026, 9, 5).unwrap(),
    ));
    context.total_net = "400.00".to_string();
    context.total_vat = "19.00".to_string();
    context.total_gross = "419.00".to_string();
    context.line_items = super::parse_invoice_pdf_line_items(&serde_json::json!([
        {
            "description": "Dolmetscherstunden", "quantity": "2", "unit_price": "50",
            "vat_rate": "19", "line_net": "100", "line_vat": "19", "line_gross": "119",
            "is_cost_passthrough": false
        },
        {
            "description": "Terminorganisation", "quantity": "1", "unit_price": "100",
            "vat_rate": "0", "line_net": "100", "line_vat": "0", "line_gross": "100",
            "is_cost_passthrough": false
        },
        {
            "description": "Klinikrechnung", "quantity": "1", "unit_price": "200",
            "vat_rate": "0", "line_net": "200", "line_vat": "0", "line_gross": "200",
            "is_cost_passthrough": true
        }
    ]));

    let text = pdf_text(&context);
    assert!(text.contains("Rechnungsempfänger"), "{text}");
    assert!(text.contains("Ivan Zahler"));
    assert!(text.contains("Kyivska 5"));
    assert!(text.contains("01001 Kyiv"));
    assert!(text.contains("Ukraine"));
    assert!(
        !text.contains("USt-IdNr.:"),
        "no recipient VAT id without one"
    );
    // The recipient's USt-IdNr. when known, under the address.
    context.recipient.vat_id = Some("DE987654321".to_string());
    let company_text = pdf_text(&context);
    context.recipient.vat_id = None;
    let address_at = company_text.find("01001 Kyiv").unwrap();
    let vat_id_at = company_text
        .find("USt-IdNr.: DE987654321")
        .unwrap_or_else(|| panic!("{company_text}"));
    assert!(address_at < vat_id_at, "{company_text}");
    // Return address line of the agency above the recipient.
    assert!(text.contains("Albert-Schweitzer-Straße 56 · 81735 München"));
    assert!(text.contains("Leistungszeitraum"));
    assert!(text.contains("01.09.2026 – 05.09.2026"));
    assert!(text.contains("Rechnungsnummer"));
    assert!(text.contains("Rechnungsdatum"));
    // The order number is not printed (owner 2026-12-13).
    assert!(!text.contains("A-20260927-0001-FAMILIE-KOPF-2"), "{text}");
    assert!(!text.contains("Auftrag"), "{text}");
    // VAT breakdown per rate and the totals.
    assert!(text.contains("19 %"));
    assert!(text.contains("0 % (steuerbefreit)"));
    assert!(text.contains("Durchlaufende Posten (0 %)"));
    assert!(text.contains("119,00 €"));
    assert!(text.contains("200,00 €"));
    assert!(text.contains("Summe"));
    assert!(text.contains("Rechnungsbetrag"));
    assert!(text.contains("419,00 €"));
    assert!(text.contains("Steuerbefreiung: Steuerfreie Heilbehandlung nach § 4 Nr. 14 UStG"));
    // Settlement state and the patient's birth date are not invoice content.
    for absent in [
        "Status",
        "Bezahlt",
        "Offener Betrag",
        "Geburtsdatum",
        "01.01.1990",
    ] {
        assert!(!text.contains(absent), "{absent} must not be printed");
    }

    // A single service day prints as the service date; no exempt line, no note.
    context.service_period = Some((
        NaiveDate::from_ymd_opt(2026, 9, 3).unwrap(),
        NaiveDate::from_ymd_opt(2026, 9, 3).unwrap(),
    ));
    context
        .line_items
        .retain(|line| line.vat_rate_value > rust_decimal::Decimal::ZERO);
    let text = pdf_text(&context);
    assert!(text.contains("Leistungsdatum"));
    assert!(text.contains("03.09.2026"));
    assert!(!text.contains("§ 4 Nr. 14"));
}

/// § 14 Abs. 4 Nr. 6 UStG: a final invoice without dated services still
/// names the time of supply (QA D-11).
#[test]
fn an_invoice_without_service_dates_still_names_the_time_of_supply() {
    let mut context = sample_context();
    context.language = "de".to_string();
    context.service_period = None;
    let text = pdf_text(&context);
    assert!(text.contains("Leistungsdatum"), "{text}");
    assert!(text.contains("entspricht dem Rechnungsdatum"), "{text}");

    // The formal note under every invoice (owner 2026-12-13) is not the
    // service-date row these checks are about.
    let without_note = |text: String| {
        text.replace(
            "Wenn nicht anders angegeben entspricht das Leistungsdatum dem Rechnungsdatum.",
            "",
        )
    };
    context.services_not_rendered = document::ServicesNotRendered::All;
    let text = without_note(pdf_text(&context));
    assert!(text.contains("Leistung noch nicht erbracht"), "{text}");
    assert!(!text.contains("entspricht dem Rechnungsdatum"), "{text}");
    assert!(!text.contains("Übrige Leistungen"), "{text}");

    // The advance invoice is a prepayment request by its title.
    context.invoice_type = "advance".to_string();
    let text = without_note(pdf_text(&context));
    assert!(!text.contains("Leistungsdatum"), "{text}");
    assert!(!text.contains("noch nicht erbracht"), "{text}");
}

/// Owner 2026-11-17: money received before the invoice is stated with its
/// day; nothing left to pay, no due date; an advance names the expected
/// period, a period known only by its end prints its month.
#[test]
fn money_received_before_the_invoice_and_the_service_period_are_printed() {
    let day = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
    let mut context = sample_context();
    context.language = "de".to_string();
    context.invoice_type = "advance".to_string();
    context.service_period = Some((day(11, 20), day(11, 25)));
    context.received_payment = Some(document::ReceivedPayment {
        received_on: day(11, 15),
        amount: rust_decimal::Decimal::new(145, 0),
    });
    let text = pdf_text(&context);
    assert!(
        text.contains("Voraussichtlicher Leistungszeitraum"),
        "{text}"
    );
    assert!(text.contains("20.11.2026 – 25.11.2026"), "{text}");
    assert!(text.contains("Zahlung erhalten am"), "{text}");
    assert!(text.contains("15.11.2026"), "{text}");
    assert!(text.contains("Bereits bezahlt"), "{text}");
    assert!(!text.contains("30.06.2026"), "{text}");

    // A part payment: its amount, what is left and the due date.
    context.received_payment = Some(document::ReceivedPayment {
        received_on: day(11, 15),
        amount: rust_decimal::Decimal::new(100, 0),
    });
    let text = pdf_text(&context);
    assert!(text.contains("100,00 €"), "{text}");
    assert!(text.contains("45,00 €"), "{text}");
    assert!(text.contains("30.06.2026"), "{text}");
    assert!(!text.contains("Bereits bezahlt"), "{text}");

    // More than the invoice (QA verify2 B-1): the invoice takes its
    // amount, the excess is printed as credit, nothing is left to pay.
    context.received_payment = Some(document::ReceivedPayment {
        received_on: day(11, 15),
        amount: rust_decimal::Decimal::new(200, 0),
    });
    let text = pdf_text(&context);
    // 200,00 only in the header line; the summary deducts 145,00.
    assert_eq!(text.matches("200,00 €").count(), 1, "{text}");
    assert!(text.contains("145,00 €"), "{text}");
    assert!(text.contains("Überzahlung (Guthaben)"), "{text}");
    assert!(text.contains("55,00 €"), "{text}");
    assert!(text.contains("0,00 €"), "{text}");
    assert!(text.contains("Bereits bezahlt"), "{text}");
    assert_eq!(
        super::einvoice_received_note(
            context.received_payment.unwrap(),
            rust_decimal::Decimal::new(145, 0),
            "EUR"
        ),
        "Zahlung erhalten am 15.11.2026: 200,00 €; auf die Rechnung angerechnet 145,00 €; Überzahlung (Guthaben) 55,00 €"
    );

    // Staff set the period: only its end known on a final invoice.
    context.invoice_type = "final".to_string();
    context.received_payment = None;
    context.stated_service_period = Some(document::StatedServicePeriod {
        from: None,
        to: day(12, 31),
    });
    let text = pdf_text(&context);
    assert!(text.contains("Leistungszeitraum"), "{text}");
    assert!(text.contains("bis 12.2026"), "{text}");
    assert!(!text.contains("Voraussichtlicher"), "{text}");
    assert!(!text.contains("Zahlung erhalten am"), "{text}");

    // Nothing rendered yet: the statement, and the order's planned
    // period as the expected one.
    context.stated_service_period = None;
    context.service_period = None;
    context.services_not_rendered = document::ServicesNotRendered::All;
    context.expected_service_period = Some((day(11, 20), day(11, 25)));
    let text = pdf_text(&context);
    assert!(text.contains("Leistung noch nicht erbracht"), "{text}");
    assert!(
        text.contains("Voraussichtlicher Leistungszeitraum"),
        "{text}"
    );
    assert!(text.contains("20.11.2026 – 25.11.2026"), "{text}");
    context.services_not_rendered = document::ServicesNotRendered::None;
    context.expected_service_period = None;

    // The same rows in the patient's languages.
    context.invoice_type = "advance".to_string();
    context.stated_service_period = None;
    context.received_payment = Some(document::ReceivedPayment {
        received_on: day(11, 15),
        amount: rust_decimal::Decimal::new(145, 0),
    });
    for (language, received, paid) in [
        ("ru", "Оплата получена", "Уже оплачено"),
        ("uk", "Оплату отримано", "Вже сплачено"),
        ("en", "Payment received on", "Already paid"),
    ] {
        context.language = language.to_string();
        let text = pdf_text(&context);
        assert!(text.contains(received), "{language}: {text}");
        assert!(text.contains(paid), "{language}: {text}");
    }
}

/// QA 2026-11-10, D-01: the release check announced "Leistung noch nicht
/// erbracht" and the invoice printed a date taken from planned
/// appointments. No rendered service: no date at all. Rendered and
/// planned services together: the date of the rendered ones and the
/// statement next to it.
#[test]
fn services_billed_ahead_are_stated_whatever_dates_are_known() {
    // Days in the past, so they never equal the invoice date of the run.
    let day = |day| NaiveDate::from_ymd_opt(2026, 3, day).unwrap();
    let mut context = sample_context();
    context.language = "de".to_string();

    // A period handed in with "none rendered" is never printed.
    context.service_period = Some((day(10), day(28)));
    context.services_not_rendered = document::ServicesNotRendered::All;
    let text = pdf_text(&context);
    assert!(text.contains("Leistungsdatum"), "{text}");
    assert!(text.contains("Leistung noch nicht erbracht"), "{text}");
    for absent in ["Leistungszeitraum", "10.03.2026", "28.03.2026"] {
        assert!(!text.contains(absent), "{absent}: {text}");
    }

    // Mixed: the day of the rendered service stays, the rest is named.
    context.service_period = Some((day(10), day(10)));
    context.services_not_rendered = document::ServicesNotRendered::Some;
    let text = pdf_text(&context);
    assert!(text.contains("Leistungsdatum"), "{text}");
    assert!(text.contains("10.03.2026"), "{text}");
    assert!(text.contains("Übrige Leistungen"), "{text}");
    assert!(text.contains("Leistung noch nicht erbracht"), "{text}");

    // Mixed without a dated rendered service: the invoice date dates
    // them, the statement stays.
    context.service_period = None;
    let text = pdf_text(&context);
    assert!(text.contains("entspricht dem Rechnungsdatum"), "{text}");
    assert!(text.contains("Übrige Leistungen"), "{text}");
    assert!(text.contains("Leistung noch nicht erbracht"), "{text}");

    // The same statement in the patient's languages.
    for (language, label, statement) in [
        ("ru", "Остальные услуги", "услуги ещё не оказаны"),
        ("uk", "Решта послуг", "послуги ще не надано"),
        ("en", "Other services", "not yet rendered"),
    ] {
        context.language = language.to_string();
        let text = pdf_text(&context);
        assert!(text.contains(label), "{language}: {text}");
        assert!(text.contains(statement), "{language}: {text}");
    }

    // Everything rendered: neither the statement nor the extra cell.
    context.language = "de".to_string();
    context.service_period = Some((day(10), day(10)));
    context.services_not_rendered = document::ServicesNotRendered::None;
    let text = pdf_text(&context);
    assert!(!text.contains("noch nicht erbracht"), "{text}");
    assert!(!text.contains("Übrige Leistungen"), "{text}");

    // The e-invoice note says what the printed invoice says.
    assert_eq!(
        super::einvoice_service_note(document::ServicesNotRendered::None),
        None
    );
    assert_eq!(
        super::einvoice_service_note(document::ServicesNotRendered::All).as_deref(),
        Some("Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)")
    );
    assert_eq!(
        super::einvoice_service_note(document::ServicesNotRendered::Some).as_deref(),
        Some(
            "Übrige Leistungen: Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)"
        )
    );
}

/// The advance invoice of the QA walkthrough (order A-20260928-0005): a
/// 1,000 prepayment split over the quote's VAT groups, 374.83 of it in
/// the 19 % group.
fn walkthrough_advance() -> document::DeductedAdvance {
    let advance_lines = serde_json::json!([
        {
            "description": "Anzahlung gemäß Angebot KV-1 – Anteil 19 % USt.",
            "quantity": "1", "unit_price": "314.98", "vat_rate": "19",
            "is_cost_passthrough": false,
            "line_net": "314.98", "line_vat": "59.85", "line_gross": "374.83",
            "source": "advance_prepayment"
        },
        {
            "description": "Anzahlung gemäß Angebot KV-1 – Anteil 0 % USt.",
            "quantity": "1", "unit_price": "625.17", "vat_rate": "0",
            "is_cost_passthrough": false,
            "line_net": "625.17", "line_vat": "0", "line_gross": "625.17",
            "source": "advance_prepayment"
        }
    ]);
    let amount = rust_decimal::Decimal::new(1000, 0);
    document::DeductedAdvance {
        invoice_number: "INV-ADV-1".to_string(),
        issue_date: NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(),
        rows: document::deducted_advance_rows(
            &document::advance_vat_rows(&advance_lines, &[]),
            amount,
        ),
    }
}

fn walkthrough_settlement_context() -> InvoicePdfContext {
    let mut context = sample_context();
    context.language = "de".to_string();
    context.total_net = "3360.00".to_string();
    context.total_vat = "248.90".to_string();
    context.total_gross = "3608.90".to_string();
    context.prepayment_applied_amount = "1000.00".to_string();
    context.deducted_advances = vec![walkthrough_advance()];
    context.line_items = super::parse_invoice_pdf_line_items(&serde_json::json!([
        {
            "description": "Dolmetscherleistung", "quantity": "13.1", "unit_price": "100",
            "vat_rate": "19", "line_net": "1310", "line_vat": "248.90",
            "line_gross": "1558.90", "is_cost_passthrough": false
        },
        {
            "description": "Organisation der Behandlung", "quantity": "1",
            "unit_price": "2050", "vat_rate": "0", "line_net": "2050", "line_vat": "0",
            "line_gross": "2050", "is_cost_passthrough": false
        }
    ]));
    context
}

/// § 14 Abs. 5 Satz 2 UStG: the settlement invoice deducts each advance
/// invoice by number and date with its net and VAT per rate (D-12).
#[test]
fn settlement_invoice_deducts_each_advance_with_its_vat_per_rate() {
    let mut context = walkthrough_settlement_context();
    let text = pdf_text(&context);
    // The full delivery per rate stays on the invoice.
    assert!(text.contains("1.558,90 €"), "{text}");
    assert!(text.contains("3.608,90 €"), "{text}");
    assert!(text.contains("ABZÜGLICH GELEISTETER ANZAHLUNGEN"), "{text}");
    assert!(
        text.contains("Anzahlungsrechnung INV-ADV-1 vom 20.09.2026"),
        "{text}"
    );
    // The advance per rate: 19 % 314.98 + 59.85 VAT, 0 % 625.17.
    for amount in ["-314,98 €", "-59,85 €", "-374,83 €", "-625,17 €"] {
        assert!(text.contains(amount), "{amount} missing: {text}");
    }
    // What remains: 2,419.85 net + 189.05 VAT (248.90 - 59.85).
    assert!(text.contains("Verbleibender Betrag"), "{text}");
    for amount in ["2.419,85 €", "189,05 €", "2.608,90 €", "-1.000,00 €"] {
        assert!(text.contains(amount), "{amount} missing: {text}");
    }
    assert!(text.contains("Verbleibender Zahlbetrag"), "{text}");
    // One advance: no separate advance total.
    assert!(!text.contains("Summe Anzahlungen"), "{text}");

    // Two advances get a total of the deducted advances.
    let mut second = walkthrough_advance();
    second.invoice_number = "INV-ADV-2".to_string();
    second.rows = document::deducted_advance_rows(&second.rows, rust_decimal::Decimal::new(500, 0));
    context.deducted_advances.push(second);
    context.prepayment_applied_amount = "1500.00".to_string();
    let text = pdf_text(&context);
    assert!(text.contains("Anzahlungsrechnung INV-ADV-2 vom 20.09.2026"));
    assert!(text.contains("Summe Anzahlungen"), "{text}");
    assert!(text.contains("-1.500,00 €"), "{text}");
    assert!(text.contains("2.108,90 €"), "{text}");

    // The patient's language prints the same block.
    let mut russian = walkthrough_settlement_context();
    russian.language = "ru".to_string();
    let text = pdf_text(&russian);
    assert!(text.contains("ЗА ВЫЧЕТОМ ПОЛУЧЕННЫХ ПРЕДОПЛАТ"), "{text}");
    assert!(
        text.contains("Авансовый счёт INV-ADV-1 от 20.09.2026"),
        "{text}"
    );
    assert!(text.contains("Остаток к оплате"), "{text}");
}

#[test]
fn einvoice_note_states_the_vat_of_each_deducted_advance() {
    let dec = |raw: &str| rust_decimal::Decimal::from_str_exact(raw).unwrap();
    assert_eq!(
        super::einvoice_prepayment_note(
            &[walkthrough_advance()],
            "EUR",
            (dec("3360.00"), dec("248.90"), dec("3608.90")),
        )
        .as_deref(),
        Some(concat!(
            "Abzüglich geleisteter Anzahlungen (§ 14 Abs. 5 Satz 2 UStG): ",
            "Anzahlungsrechnung INV-ADV-1 vom 20.09.2026: ",
            "19 %: Netto 314,98 €, MwSt. 59,85 €, Brutto 374,83 €; ",
            "0 % (steuerbefreit): Netto 625,17 €, MwSt. 0,00 €, Brutto 625,17 €. ",
            "Verbleibender Betrag: Netto 2.419,85 €, MwSt. 189,05 €, Brutto 2.608,90 €."
        ))
    );
    assert_eq!(
        super::einvoice_prepayment_note(&[], "EUR", (dec("1"), dec("0"), dec("1"))),
        None
    );
}

mod released_invoice_tests {
    use super::super::changes_released_notes;

    #[test]
    fn only_another_text_changes_a_released_remark() {
        assert!(!changes_released_notes(None, Some("Bitte zahlen")));
        assert!(!changes_released_notes(Some("  "), Some("Bitte zahlen")));
        assert!(!changes_released_notes(
            Some(" Bitte zahlen "),
            Some("Bitte zahlen")
        ));
        assert!(!changes_released_notes(
            Some("Bitte zahlen"),
            Some("Bitte zahlen\n")
        ));
        assert!(changes_released_notes(
            Some("Neuer Text"),
            Some("Bitte zahlen")
        ));
        assert!(changes_released_notes(Some("Neuer Text"), None));
    }
}

mod patient_invoice_redaction_tests {
    use super::super::redact_patient_invoice_payload;
    use serde_json::json;

    #[test]
    fn portal_payload_drops_staff_context_but_keeps_what_the_patient_sees() {
        let mut invoice = json!({
            "invoice_number": "INV-1",
            "total_gross": "1612",
            "visibility_note": "internal",
            "notes": "Bitte überweisen Sie bis zum Fälligkeitsdatum.",
            "internal_note": "Patient will in Raten zahlen – mit CEO klären",
            "available_prepayments": [{ "invoice_number": "INV-A", "available_amount": "700" }],
            "supporting_documents": [{ "auto_name": "Hotel original.pdf" }],
            "contract_id": "c",
            "payer_relation_options": [{ "related_name": "Brother" }],
            "payer": { "contact_name": "Ivan", "notes": "calls after 6pm" },
            "prepayment_allocations": [{ "amount_gross": "300" }],
            "portal_visibility": {
                "amounts_visible_to_patient": true,
                "line_items_visible_to_patient": true
            },
            "line_items": [{
                "description": "Hotel · HI-1",
                "quantity": "1",
                "unit_price": "481.5",
                "vat_rate": "0",
                "line_gross": "481.5",
                "is_cost_passthrough": true,
                "source_document_id": "d",
                "source_external_invoice_id": "e",
                "vat_source_explanation": "VAT is a legacy snapshot",
                "provider_id": "p"
            }, {
                "description": "Concierge-Begleitung",
                "quantity": "2",
                "unit_price": "240",
                "discount_percent": "10",
                "discount_amount": "48.00",
                "vat_rate": "19",
                "line_gross": "514.08"
            }]
        });
        redact_patient_invoice_payload(&mut invoice);

        for key in [
            "visibility_note",
            "internal_note",
            "available_prepayments",
            "supporting_documents",
            "contract_id",
            "payer_relation_options",
        ] {
            assert!(invoice.get(key).is_none(), "{key}");
        }
        // The printed customer remark stays: it is on the invoice anyway.
        assert_eq!(
            invoice["notes"],
            "Bitte überweisen Sie bis zum Fälligkeitsdatum."
        );
        assert!(invoice["payer"].get("notes").is_none());
        assert_eq!(invoice["payer"]["contact_name"], "Ivan");
        assert_eq!(invoice["total_gross"], "1612");
        assert_eq!(invoice["prepayment_allocations"][0]["amount_gross"], "300");
        let line = &invoice["line_items"][0];
        assert_eq!(line["description"], "Hotel · HI-1");
        assert_eq!(line["line_gross"], "481.5");
        assert_eq!(line["is_cost_passthrough"], true);
        for key in [
            "source_document_id",
            "source_external_invoice_id",
            "vat_source_explanation",
            "provider_id",
        ] {
            assert!(line.get(key).is_none(), "{key}");
        }
        // The line discount reaches the portal, so the patient's line adds up
        // like the PDF «Rabatt 10 %: −48,00 € netto» (QA E-2 2026-11-30).
        let discounted = &invoice["line_items"][1];
        assert_eq!(discounted["discount_percent"], "10");
        assert_eq!(discounted["discount_amount"], "48.00");
    }
}

mod ledger_year_tests {
    use super::super::{AccountingLedgerQuery, accounting_ledger_year};
    use chrono::Datelike;

    #[test]
    fn the_default_ledger_year_is_the_berlin_year() {
        let query = |year| AccountingLedgerQuery {
            currency: None,
            year,
            patient_id: None,
        };
        assert_eq!(accounting_ledger_year(&query(Some(2024))), 2024);
        assert_eq!(
            accounting_ledger_year(&query(None)),
            crate::app_time::today().year()
        );
    }
}

mod invoice_pdf_money_tests {
    use super::super::{format_invoice_pdf_deduction, format_invoice_pdf_money};

    #[test]
    fn prints_deductions_negative_without_a_negative_zero() {
        assert_eq!(format_invoice_pdf_deduction("0", "EUR"), "0,00 €");
        assert_eq!(format_invoice_pdf_deduction("0.00", "EUR"), "0,00 €");
        assert_eq!(format_invoice_pdf_deduction("50", "EUR"), "-50,00 €");
    }

    #[test]
    fn prints_german_money_with_two_decimals_and_grouping() {
        assert_eq!(format_invoice_pdf_money("428.4", "EUR"), "428,40 €");
        assert_eq!(format_invoice_pdf_money("38260.6", "EUR"), "38.260,60 €");
        assert_eq!(format_invoice_pdf_money("1234567", "EUR"), "1.234.567,00 €");
        assert_eq!(format_invoice_pdf_money("0", "EUR"), "0,00 €");
        assert_eq!(format_invoice_pdf_money("-0", "EUR"), "0,00 €");
        assert_eq!(format_invoice_pdf_money("-15.5", "EUR"), "-15,50 €");
        assert_eq!(format_invoice_pdf_money("99.999", "CHF"), "100,00 CHF");
        assert_eq!(format_invoice_pdf_money("garbage", "EUR"), "0,00 €");
    }

    #[test]
    fn a_cancelled_invoice_owes_nothing() {
        use super::super::invoice_balance_due;
        use rust_decimal::Decimal;
        let total = Decimal::new(113050, 2);
        assert_eq!(
            invoice_balance_due(
                "cancelled",
                total,
                Decimal::ZERO,
                Decimal::ZERO,
                Decimal::ZERO
            ),
            Decimal::ZERO
        );
        assert_eq!(
            invoice_balance_due("sent", total, Decimal::ZERO, Decimal::ZERO, Decimal::ZERO),
            total
        );
        // 1,000 final, 300 advance credited: 700 open.
        assert_eq!(
            invoice_balance_due(
                "partially_paid",
                Decimal::new(1000, 0),
                Decimal::ZERO,
                Decimal::ZERO,
                Decimal::new(300, 0),
            ),
            Decimal::new(700, 0)
        );
    }

    #[test]
    fn prints_quantities_and_rates_with_the_invoice_language_decimal_mark() {
        use super::super::format_invoice_pdf_number;
        assert_eq!(format_invoice_pdf_number("de", "2.5"), "2,5");
        assert_eq!(format_invoice_pdf_number("de", "7.00"), "7");
        assert_eq!(format_invoice_pdf_number("ru", "1.25"), "1,25");
        assert_eq!(format_invoice_pdf_number("en", "2.50"), "2.5");
        assert_eq!(format_invoice_pdf_number("de", "10"), "10");
    }

    #[test]
    fn dates_the_invoice_on_the_german_calendar_day() {
        use chrono::{NaiveDate, TimeZone, Utc};
        // 00:30 CEST on 1 July is 22:30 UTC on 30 June.
        let issued_at = Utc.with_ymd_and_hms(2026, 6, 30, 22, 30, 0).unwrap();
        assert_eq!(
            super::super::invoice_document_date(issued_at),
            NaiveDate::from_ymd_opt(2026, 7, 1).unwrap()
        );
        let midday = Utc.with_ymd_and_hms(2026, 1, 15, 12, 0, 0).unwrap();
        assert_eq!(
            super::super::invoice_document_date(midday),
            NaiveDate::from_ymd_opt(2026, 1, 15).unwrap()
        );
    }

    #[test]
    fn prints_midpoint_amounts_rounded_half_away_from_zero() {
        assert_eq!(format_invoice_pdf_money("45.125", "EUR"), "45,13 €");
        assert_eq!(format_invoice_pdf_money("-45.125", "EUR"), "-45,13 €");
    }
}

mod invoice_line_rounding_tests {
    use super::super::{compute_invoice_line_parts, decimal_to_string, proportional_share};
    use rust_decimal::Decimal;

    #[test]
    fn invoice_line_matches_the_quote_for_two_and_a_half_hours_at_95_euro() {
        let (net, vat, gross) = compute_invoice_line_parts(
            Decimal::new(25, 1),
            Decimal::new(95, 0),
            Decimal::new(19, 0),
            Decimal::ZERO,
        );
        assert_eq!(net, Decimal::new(23750, 2));
        assert_eq!(vat, Decimal::new(4513, 2));
        assert_eq!(gross, Decimal::new(28263, 2));
        assert_eq!(decimal_to_string(gross), "282.63");
    }

    #[test]
    fn proportional_shares_round_half_away_from_zero() {
        // 90.25 x 1 / 2 = 45.125 -> 45.13; the negative (credit) side mirrors it.
        let amount = Decimal::new(9025, 2);
        assert_eq!(
            proportional_share(amount, Decimal::ONE, Decimal::TWO),
            Decimal::new(4513, 2)
        );
        assert_eq!(
            proportional_share(-amount, Decimal::ONE, Decimal::TWO),
            Decimal::new(-4513, 2)
        );
    }
}

mod invoice_cash_target_tests {
    use super::super::{
        CreditedAdvanceSplit, InvoicePaymentContext, credit_notes, document, invoice_cash_targets,
    };
    use rust_decimal::Decimal;
    use serde_json::json;
    use uuid::Uuid;

    fn dec(raw: &str) -> Decimal {
        Decimal::from_str_exact(raw).unwrap()
    }

    /// INV-20260928-0014 of the QA walkthrough (D-16): 1,558.90 at 19 %
    /// (248.90 VAT), 850 medical care and 1,200 pass-through costs, less a
    /// 226.10 credit note on the 19 % line; the 1,000 advance was credited.
    fn walkthrough_final() -> (InvoicePaymentContext, Vec<credit_notes::ExistingCredit>) {
        let context = InvoicePaymentContext {
            invoice_id: Uuid::nil(),
            order_id: Some(Uuid::nil()),
            patient_id: Some(Uuid::nil()),
            invoice_number: "INV-20260928-0014".to_string(),
            invoice_status: "sent".to_string(),
            total_vat: dec("248.90"),
            total_gross: dec("3608.90"),
            credited_amount: dec("226.10"),
            prepayment_applied_amount: dec("1000"),
            currency: "EUR".to_string(),
            line_items: json!([
                {
                    "description": "Interpreter support", "vat_rate": "19",
                    "is_cost_passthrough": false,
                    "line_net": "1310", "line_vat": "248.90", "line_gross": "1558.90"
                },
                {
                    "description": "Organisation der Behandlung", "vat_rate": "0",
                    "is_cost_passthrough": false,
                    "line_net": "850", "line_vat": "0", "line_gross": "850"
                },
                {
                    "description": "Klinikrechnung", "vat_rate": "0",
                    "is_cost_passthrough": true,
                    "line_net": "1200", "line_vat": "0", "line_gross": "1200"
                }
            ]),
        };
        let credit = credit_notes::ExistingCredit {
            vat: dec("36.10"),
            gross: dec("226.10"),
            lines: Some(vec![credit_notes::CreditNoteLine {
                invoice_line_index: 0,
                description: "Interpreter support".to_string(),
                quantity: None,
                unit_price: None,
                vat_rate: dec("19"),
                is_cost_passthrough: false,
                discount_percent: Decimal::ZERO,
                net: dec("190"),
                vat: dec("36.10"),
                gross: dec("226.10"),
            }]),
        };
        (context, vec![credit])
    }

    /// The advance INV-20260928-0012 (1,000 over the composition of the
    /// earlier quote), as the settlement invoice deducts it.
    fn walkthrough_advance() -> document::DeductedAdvance {
        let lines = json!([
            {
                "description": "Anzahlung – Anteil 0 % USt.", "vat_rate": "0",
                "is_cost_passthrough": false,
                "line_net": "336.63", "line_vat": "0", "line_gross": "336.63"
            },
            {
                "description": "Anzahlung – Anteil 19 % USt.", "vat_rate": "19",
                "is_cost_passthrough": false,
                "line_net": "314.98", "line_vat": "59.85", "line_gross": "374.83"
            },
            {
                "description": "Anzahlung – Anteil Auslagen", "vat_rate": "0",
                "is_cost_passthrough": true,
                "line_net": "288.54", "line_vat": "0", "line_gross": "288.54"
            }
        ]);
        document::DeductedAdvance {
            invoice_number: "INV-20260928-0012".to_string(),
            issue_date: chrono::NaiveDate::from_ymd_opt(2026, 9, 28).unwrap(),
            rows: document::deducted_advance_rows(
                &document::advance_vat_rows(&lines, &[]),
                dec("1000"),
            ),
        }
    }

    #[test]
    fn settlement_cash_pays_what_the_advance_left_of_each_category() {
        let (context, credits) = walkthrough_final();
        let credited = CreditedAdvanceSplit::of(&[walkthrough_advance()]);
        assert_eq!(credited.passthrough_gross, dec("288.54"));
        assert_eq!(credited.service_vat, dec("59.85"));

        // The final payment of 2,382.80: 1,200 - 288.54 pass-through and
        // 212.80 - 59.85 VAT, not 845.26 and 149.89 pro rata over the whole
        // invoice.
        let targets = invoice_cash_targets(&context, &credits, credited, dec("2382.80"));
        assert_eq!(
            targets,
            [
                ("service_revenue", dec("1471.34"), dec("152.95")),
                ("cost_passthrough_revenue", dec("911.46"), dec("0")),
                ("patient_credit", dec("0"), dec("0")),
            ]
        );
        // With the advance's 288.54 + 59.85 the order books 1,200 pass-through
        // and 212.80 VAT, as invoiced.
        assert_eq!(targets[1].1 + credited.passthrough_gross, dec("1200"));
        assert_eq!(targets[0].2 + credited.service_vat, dec("212.80"));

        // A part payment takes its share of what remains.
        let targets = invoice_cash_targets(&context, &credits, credited, dec("1000"));
        assert_eq!(
            targets[1],
            ("cost_passthrough_revenue", dec("382.52"), dec("0"))
        );
        assert_eq!(targets[0].2, dec("64.19"));
        // Cash beyond the open amount is patient credit.
        let targets = invoice_cash_targets(&context, &credits, credited, dec("2400"));
        assert_eq!(targets[1].1, dec("911.46"));
        assert_eq!(targets[2], ("patient_credit", dec("17.20"), dec("0")));
    }

    #[test]
    fn invoices_without_credited_advances_keep_the_whole_invoice_split() {
        let (mut context, credits) = walkthrough_final();
        context.prepayment_applied_amount = Decimal::ZERO;
        let targets = invoice_cash_targets(
            &context,
            &credits,
            CreditedAdvanceSplit::default(),
            dec("3382.80"),
        );
        assert_eq!(
            targets,
            [
                ("service_revenue", dec("2182.80"), dec("212.80")),
                ("cost_passthrough_revenue", dec("1200"), dec("0")),
                ("patient_credit", dec("0"), dec("0")),
            ]
        );
    }
}

mod cancelled_service_invoice_tests {
    use super::super::{check_cancelled_quote_line_request, quote_line_service_cancelled};
    use rust_decimal::Decimal;
    use serde_json::json;
    use std::collections::{BTreeMap, BTreeSet};
    use uuid::Uuid;

    #[test]
    fn quote_line_service_cancelled_detects_cancelled_source_service_ids() {
        let cancelled_id = Uuid::new_v4();
        let active_id = Uuid::new_v4();
        let cancelled = BTreeSet::from([cancelled_id]);

        assert!(quote_line_service_cancelled(
            &json!({ "source_order_leistung_id": cancelled_id.to_string() }),
            &cancelled,
        ));
        assert!(!quote_line_service_cancelled(
            &json!({ "source_order_leistung_id": active_id.to_string() }),
            &cancelled,
        ));
        assert!(!quote_line_service_cancelled(
            &json!({ "description": "Legacy quote line without link" }),
            &cancelled,
        ));
        assert!(!quote_line_service_cancelled(
            &json!({ "source_order_leistung_id": "not-a-uuid" }),
            &cancelled,
        ));
    }

    #[test]
    fn cancelled_quote_line_is_refused_when_selected_for_interim_invoicing() {
        let cancelled_id = Uuid::new_v4();
        let active_id = Uuid::new_v4();
        let cancelled = BTreeSet::from([cancelled_id]);
        let cancelled_line = json!({ "source_order_leistung_id": cancelled_id.to_string() });
        let active_line = json!({ "source_order_leistung_id": active_id.to_string() });

        let requested_cancelled = BTreeMap::from([(0usize, Decimal::ONE)]);
        assert_eq!(
            check_cancelled_quote_line_request(
                &cancelled_line,
                0,
                &requested_cancelled,
                &cancelled
            ),
            Err("A cancelled service cannot be invoiced")
        );

        let requested_other = BTreeMap::from([(1usize, Decimal::ONE)]);
        assert_eq!(
            check_cancelled_quote_line_request(&cancelled_line, 0, &requested_other, &cancelled),
            Ok(true)
        );
        assert_eq!(
            check_cancelled_quote_line_request(&active_line, 1, &requested_other, &cancelled),
            Ok(false)
        );
    }
}
