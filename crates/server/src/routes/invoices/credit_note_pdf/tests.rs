use super::*;
use chrono::NaiveDate;
use std::str::FromStr;

fn dec(value: &str) -> Decimal {
    Decimal::from_str(value).unwrap()
}

fn context(lines: Option<Vec<CreditNoteLine>>, transaction_type: &str) -> CreditNotePdfContext {
    CreditNotePdfContext {
        invoice_line_terms: Vec::new(),
        credit_note_id: Uuid::nil(),
        invoice_id: Uuid::nil(),
        patient_id: Some(Uuid::nil()),
        transaction_type: transaction_type.to_string(),
        document_number: "CN-2026-000001".to_string(),
        reversed_document_number: None,
        reversed_issued_on: None,
        reason: "Hotel nicht in Anspruch genommen".to_string(),
        issued_on: NaiveDate::from_ymd_opt(2026, 9, 27).unwrap(),
        currency: "EUR".to_string(),
        amount_net: dec("481.50"),
        amount_vat: Decimal::ZERO,
        amount_gross: dec("481.50"),
        lines,
        credit_portal_visible: true,
        invoice_number: "INV-20260901-0001".to_string(),
        invoice_date: NaiveDate::from_ymd_opt(2026, 9, 1).unwrap(),
        invoice_status: "sent".to_string(),
        invoice_portal_visible: true,
        hide_amounts_from_patient: false,
        pdf_visible_to_patient: true,
        order_number: Some("ORD-1".to_string()),
        patient_pid: "PT-1".to_string(),
        patient_name: "Test Patient".to_string(),
        language: "de".to_string(),
        agency: PatientPdfBrand {
            name: "GMED".to_string(),
            ..PatientPdfBrand::default()
        },
        vat_id: Some("DE123456789".to_string()),
        tax_number: None,
        recipient: Some(super::super::document::InvoiceRecipient {
            name: "Ivan Zahler".to_string(),
            street: Some("Hauptstraße 1".to_string()),
            zip: Some("10115".to_string()),
            city: Some("Berlin".to_string()),
            country: Some("Deutschland".to_string()),
            country_code: Some("DE".to_string()),
            email: None,
            is_payer: true,
            ..Default::default()
        }),
        deducted_advances: Vec::new(),
        agency_country_code: Some("DE".to_string()),
    }
}

#[test]
fn credit_note_is_addressed_like_the_invoice() {
    // The walkthrough's Rechnungskorrektur had no addressee at all.
    let bytes = build_credit_note_pdf(&context(None, "credit_note")).unwrap();
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(text.contains("Ivan Zahler"), "{text}");
    assert!(text.contains("Hauptstraße 1"), "{text}");
    assert!(text.contains("10115 Berlin"), "{text}");
}

/// Owner 2026-11-16: a credit note or Stornorechnung is not paid by a
/// date, so it prints its own date and the invoice's, never an empty
/// «Zahlbar bis» row.
#[test]
fn credit_note_and_storno_print_dates_but_no_payable_by_row() {
    let has_meta_row = |text: &str, label: &str, value: &str| {
        text.contains(&format!("{label} {value}")) || text.contains(&format!("{label}\n{value}"))
    };
    for transaction_type in ["credit_note", STORNO_DOCUMENT] {
        let bytes = build_credit_note_pdf(&context(None, transaction_type)).unwrap();
        let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
        assert!(has_meta_row(&text, "Datum", "27.09.2026"), "{text}");
        assert!(
            has_meta_row(&text, "Rechnungsdatum", "01.09.2026"),
            "{text}"
        );
        for due in ["Zahlbar bis", "Fällig am"] {
            assert!(!text.contains(due), "{transaction_type}: {text}");
        }
    }
}

#[test]
fn a_third_party_payer_reads_no_reason() {
    let mut note = context(None, "credit_note");
    let text = |note: &CreditNotePdfContext| {
        pdf_extract::extract_text_from_mem(&build_credit_note_pdf(note).unwrap()).unwrap()
    };
    assert!(text(&note).contains("Hotel nicht in Anspruch"));
    note.recipient.as_mut().unwrap().service_recipient_name = Some("Anna Patientin".into());
    assert!(!text(&note).contains("Hotel nicht in Anspruch"));
}

#[test]
fn credit_note_pdf_renders_lines_and_legacy_notes() {
    let hotel = CreditNoteLine {
        invoice_line_index: 1,
        description: "Hotel".to_string(),
        quantity: Some(dec("3")),
        unit_price: Some(dec("160.5")),
        vat_rate: Decimal::ZERO,
        is_cost_passthrough: true,
        discount_percent: Decimal::ZERO,
        net: dec("481.50"),
        vat: Decimal::ZERO,
        gross: dec("481.50"),
    };
    let bytes = build_credit_note_pdf(&context(Some(vec![hotel]), "credit_note")).unwrap();
    assert!(bytes.starts_with(b"%PDF"));
    let bytes = build_credit_note_pdf(&context(None, "reversal")).unwrap();
    assert!(bytes.starts_with(b"%PDF"));
}

#[test]
fn storno_document_prints_its_title_and_negative_totals() {
    let consultation = CreditNoteLine {
        invoice_line_index: 0,
        description: "Organisation der Behandlung".to_string(),
        quantity: Some(dec("1")),
        unit_price: Some(dec("481.50")),
        vat_rate: Decimal::ZERO,
        is_cost_passthrough: false,
        discount_percent: Decimal::ZERO,
        net: dec("481.50"),
        vat: Decimal::ZERO,
        gross: dec("481.50"),
    };
    let mut storno = context(Some(vec![consultation]), STORNO_DOCUMENT);
    storno.document_number = "STORNO-20260928-0001".to_string();
    let bytes = build_credit_note_pdf(&storno).unwrap();
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(text.contains("STORNORECHNUNG"), "{text}");
    assert!(text.contains("INV-20260901-0001"), "{text}");
    assert!(text.contains("-481,50"), "{text}");
    assert!(text.contains("Stornobetrag"), "{text}");
    assert!(!text.contains("Teilkorrektur"), "{text}");
    assert_eq!(
        storno_pdf_filename("STORNO-20260928-0001"),
        "STORNORECHNUNG-STORNO-20260928-0001.pdf"
    );
}

/// QA 2026-11-16 S2-3 (INV-20261116-0062): the final asked 1.647,30 /
/// 33,80 VAT after 1.700,00 / 93,50 VAT of advances; its Storno states
/// the released advances and the negative of that remaining amount.
#[test]
fn storno_of_a_final_mirrors_its_deducted_advances() {
    use super::super::document::{DeductedAdvance, VatBreakdownRow, VatGroupKind};
    let row = |kind, rate: &str, vat: &str, gross: &str| VatBreakdownRow {
        kind,
        rate: dec(rate),
        net: dec(gross) - dec(vat),
        vat: dec(vat),
        gross: dec(gross),
    };
    let mut storno = context(None, STORNO_DOCUMENT);
    storno.document_number = "STORNO-20261116-0010".to_string();
    storno.amount_net = dec("3220.00");
    storno.amount_vat = dec("127.30");
    storno.amount_gross = dec("3347.30");
    storno.deducted_advances = vec![
        DeductedAdvance {
            invoice_number: "INV-20261116-0058".to_string(),
            issue_date: NaiveDate::from_ymd_opt(2026, 11, 16).unwrap(),
            rows: vec![
                row(VatGroupKind::Taxed, "19", "41.79", "261.71"),
                row(VatGroupKind::ZeroRated, "0", "0", "238.29"),
            ],
        },
        DeductedAdvance {
            invoice_number: "INV-20261116-0061".to_string(),
            issue_date: NaiveDate::from_ymd_opt(2026, 11, 16).unwrap(),
            rows: vec![
                row(VatGroupKind::Taxed, "19", "51.71", "323.88"),
                row(VatGroupKind::ZeroRated, "0", "0", "223.42"),
                row(VatGroupKind::Passthrough, "0", "0", "652.70"),
            ],
        },
    ];
    let bytes = build_credit_note_pdf(&storno).unwrap();
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(
        text.to_lowercase()
            .contains("zuzüglich verrechneter anzahlungen"),
        "{text}"
    );
    assert!(text.contains("INV-20261116-0058"), "{text}");
    assert!(text.contains("Summe Anzahlungen"), "{text}");
    assert!(text.contains("1.700,00"), "{text}");
    assert!(text.contains("93,50"), "{text}");
    assert!(text.contains("Verbleibender Betrag"), "{text}");
    assert!(text.contains("-1.647,30"), "{text}");
    assert!(text.contains("-1.613,50"), "{text}");
    assert!(text.contains("-33,80"), "{text}");
    assert!(text.contains("-3.347,30"), "{text}");
    assert!(text.contains("wieder zur Verfügung"), "{text}");
}

/// QA 2026-11-16 (fix-81 open item): a credit note of 1.000,00 (19 %,
/// VAT 159,66) on a final that deducted 227,53 / VAT 36,33 there releases
/// that deduction; the final then asks 772,47 less.
#[test]
fn credit_note_of_a_final_lists_the_advances_it_released() {
    use super::super::document::{DeductedAdvance, VatBreakdownRow, VatGroupKind};
    let mut credit = context(None, "credit_note");
    credit.amount_net = dec("840.34");
    credit.amount_vat = dec("159.66");
    credit.amount_gross = dec("1000.00");
    credit.deducted_advances = vec![DeductedAdvance {
        invoice_number: "INV-20261116-0058".to_string(),
        issue_date: NaiveDate::from_ymd_opt(2026, 11, 16).unwrap(),
        rows: vec![VatBreakdownRow {
            kind: VatGroupKind::Taxed,
            rate: dec("19"),
            net: dec("191.20"),
            vat: dec("36.33"),
            gross: dec("227.53"),
        }],
    }];
    let bytes = build_credit_note_pdf(&credit).unwrap();
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(
        text.to_lowercase()
            .contains("zuzüglich freigegebener anzahlungen"),
        "{text}"
    );
    assert!(text.contains("INV-20261116-0058"), "{text}");
    assert!(text.contains("227,53"), "{text}");
    assert!(text.contains("Verbleibender Betrag"), "{text}");
    assert!(text.contains("-772,47"), "{text}");
    assert!(text.contains("-123,33"), "{text}");
    assert!(text.contains("nicht mehr verrechnet"), "{text}");

    // Its reversal states no release.
    let mut reversal = context(None, "reversal");
    reversal.deducted_advances = credit.deducted_advances.clone();
    let bytes = build_credit_note_pdf(&reversal).unwrap();
    let text = pdf_extract::extract_text_from_mem(&bytes).unwrap();
    assert!(!text.contains("INV-20261116-0058"), "{text}");
}

#[test]
fn credit_note_money_and_filenames_follow_the_invoice_notation() {
    assert_eq!(format_money(dec("-1234.5"), "EUR"), "-1.234,50 €");
    assert_eq!(format_money(dec("0"), "USD"), "0,00 USD");
    assert_eq!(
        credit_note_pdf_filename("CN-2026/000001"),
        "RECHNUNGSKORREKTUR-CN-2026-000001.pdf"
    );
}

#[test]
fn corrections_and_stornos_always_use_german_pdf_language() {
    for langs in [vec!["en"], vec!["uk"], vec!["ru"], vec!["en-GB", "ru-RU"]] {
        let owned: Vec<String> = langs.into_iter().map(str::to_string).collect();
        let resolved = super::super::resolve_invoice_pdf_language(&owned);
        assert_eq!(resolved, "de");
        assert_eq!(label(&resolved, "storno_title"), "Stornorechnung");
        assert_eq!(label(&resolved, "title"), "Rechnungskorrektur (Gutschrift)");
        assert_eq!(
            label(&resolved, "reversal_title"),
            "Storno der Rechnungskorrektur"
        );
    }
}
