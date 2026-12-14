use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::zugferd::{
    EInvoice, EInvoiceLine, EInvoiceParty, EInvoiceReference, LineDiscount, build_cii_xml,
    buyer_vat_identifier, missing_requirements,
};

pub(crate) fn dec(value: &str) -> Decimal {
    Decimal::from_str(value).unwrap()
}

pub(crate) fn sample() -> EInvoice {
    EInvoice {
        number: "INV-2026-0001".to_string(),
        invoice_type: "final".to_string(),
        issue_date: NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
        due_date: NaiveDate::from_ymd_opt(2026, 10, 1),
        service_period: Some((
            NaiveDate::from_ymd_opt(2026, 9, 15).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 15).unwrap(),
        )),
        service_note: None,
        currency: "EUR".to_string(),
        order_number: Some("ORD-1".to_string()),
        buyer_reference: None,
        note: Some("Danke & bis bald <GMed>".to_string()),
        seller: EInvoiceParty {
            name: "GMed".to_string(),
            address_line: Some("Musterstraße 1".to_string()),
            address_line_two: None,
            postcode: Some("80331".to_string()),
            city: Some("München".to_string()),
            country_code: Some("DE".to_string()),
            email: Some("billing@example.com".to_string()),
            vat_id: Some("DE123456789".to_string()),
            tax_number: None,
        },
        buyer: EInvoiceParty {
            name: "Test Patient".to_string(),
            country_code: Some("UA".to_string()),
            ..EInvoiceParty::default()
        },
        lines: vec![
            EInvoiceLine {
                name: "Koordination".to_string(),
                quantity: dec("2"),
                unit_net: dec("50"),
                line_net: dec("100"),
                line_vat: Some(dec("19")),
                vat_rate: dec("19"),
                is_cost_passthrough: false,
                unit_code: "C62",
                exemption: None,
                discount: None,
                note: Some("2. & 3. Quartal 2026".to_string()),
                service_day: None,
                service_day_end: None,
            },
            EInvoiceLine {
                name: "Klinikrechnung".to_string(),
                quantity: dec("1"),
                unit_net: dec("200"),
                line_net: dec("200"),
                line_vat: Some(Decimal::ZERO),
                vat_rate: dec("0"),
                is_cost_passthrough: true,
                unit_code: "C62",
                exemption: None,
                discount: None,
                note: None,
                service_day: None,
                service_day_end: None,
            },
        ],
        total_gross: dec("319"),
        prepaid_amount: dec("50"),
        prepaid_invoices: vec![EInvoiceReference {
            number: "INV-2026-0000".to_string(),
            issue_date: NaiveDate::from_ymd_opt(2026, 9, 1).unwrap(),
        }],
        prepayment_note: Some(
            "Abzüglich geleisteter Anzahlungen: Anzahlungsrechnung INV-2026-0000 vom 01.09.2026: Durchlaufende Posten (0 %): Netto 50,00 €, MwSt. 0,00 €, Brutto 50,00 €".to_string(),
        ),
        received_note: None,
        bank_iban: Some("DE02 1203 0000 0000 2020 51".to_string()),
        bank_bic: Some("BYLADEM1001".to_string()),
        bank_holder: Some("GMed".to_string()),
        payment_terms: None,
    }
}

pub(crate) fn sample_concierge_cents() -> EInvoice {
    let mut invoice = sample();
    invoice.number = "INV-2026-0007".to_string();
    invoice.note = None;
    invoice.prepaid_amount = Decimal::ZERO;
    invoice.prepaid_invoices.clear();
    invoice.prepayment_note = None;
    invoice.lines = ["Transfer Flughafen", "Hotelbuchung", "SIM-Karte"]
        .into_iter()
        .map(|name| EInvoiceLine {
            name: name.to_string(),
            note: None,
            service_day: None,
            service_day_end: None,
            quantity: Decimal::ONE,
            unit_net: dec("10.03"),
            line_net: dec("10.03"),
            line_vat: Some(dec("1.91")),
            vat_rate: dec("19"),
            is_cost_passthrough: false,
            unit_code: "C62",
            exemption: None,
            discount: None,
        })
        .collect();
    invoice.total_gross = dec("35.82");
    invoice
}

pub(crate) fn sample_concierge_without_line_vat() -> EInvoice {
    let mut invoice = sample_concierge_cents();
    invoice.number = "INV-2026-0009".to_string();
    for line in &mut invoice.lines {
        line.line_vat = None;
    }
    invoice
}

pub(crate) fn sample_discounted() -> EInvoice {
    let mut invoice = sample();
    invoice.number = "INV-2026-0108".to_string();
    invoice.lines[0] = EInvoiceLine {
        name: "Beratungsleistungen".to_string(),
        quantity: dec("2"),
        unit_net: dec("180"),
        line_net: dec("324"),
        line_vat: Some(dec("61.56")),
        vat_rate: dec("19"),
        is_cost_passthrough: false,
        unit_code: "C62",
        exemption: None,
        discount: Some(LineDiscount {
            percent: dec("10"),
            amount: dec("36"),
        }),
        note: None,
        service_day: None,
        service_day_end: None,
    };
    invoice.total_gross = dec("585.56");
    invoice.prepaid_amount = Decimal::ZERO;
    invoice.prepaid_invoices.clear();
    invoice.prepayment_note = None;
    invoice
}

pub(crate) fn sample_closing_final() -> EInvoice {
    let mut invoice = sample();
    invoice.number = "INV-2026-0113".to_string();
    invoice.lines = vec![EInvoiceLine {
        name: "Schlussrechnung zu Auftrag ORD-1 — bereits abgerechnet mit INV-2026-0111, INV-2026-0112"
            .to_string(),
        quantity: dec("1"),
        unit_net: Decimal::ZERO,
        line_net: Decimal::ZERO,
        line_vat: Some(Decimal::ZERO),
        vat_rate: dec("19"),
        is_cost_passthrough: false,
        unit_code: "C62",
        exemption: None,
        discount: None,
        note: None,
        service_day: None,
        service_day_end: None,
    }];
    invoice.total_gross = Decimal::ZERO;
    invoice.prepaid_amount = Decimal::ZERO;
    invoice.prepaid_invoices.clear();
    invoice.prepayment_note = None;
    invoice
}

pub(crate) fn sample_exempt_only() -> EInvoice {
    let mut invoice = sample();
    invoice.number = "INV-2026-0002".to_string();
    invoice.seller.vat_id = None;
    invoice.seller.tax_number = Some("143/123/45678".to_string());
    invoice.lines = vec![
        EInvoiceLine {
            name: "Ärztliche Konsultation".to_string(),
            quantity: dec("1"),
            unit_net: dec("145"),
            line_net: dec("145"),
            line_vat: None,
            vat_rate: dec("0"),
            is_cost_passthrough: false,
            unit_code: "C62",
            exemption: None,
            discount: None,
            note: None,
            service_day: None,
            service_day_end: None,
        },
        EInvoiceLine {
            name: "Klinikanzahlung".to_string(),
            quantity: dec("1"),
            unit_net: dec("1000"),
            line_net: dec("1000"),
            line_vat: None,
            vat_rate: dec("0"),
            is_cost_passthrough: true,
            unit_code: "C62",
            exemption: None,
            discount: None,
            note: None,
            service_day: None,
            service_day_end: None,
        },
    ];
    invoice.total_gross = dec("1145");
    invoice.prepaid_amount = Decimal::ZERO;
    invoice.prepaid_invoices.clear();
    invoice.prepayment_note = None;
    invoice.service_period = None;
    invoice
}

pub(crate) fn sample_final_with_advances() -> EInvoice {
    let mut invoice = sample();
    invoice.number = "INV-2026-0003".to_string();
    invoice.buyer = EInvoiceParty {
        name: "Beispiel GmbH".to_string(),
        address_line: Some("Industriestraße 9".to_string()),
        address_line_two: None,
        postcode: Some("50667".to_string()),
        city: Some("Köln".to_string()),
        country_code: Some("DE".to_string()),
        email: Some("rechnung@example.com".to_string()),
        vat_id: buyer_vat_identifier(Some("de 987.654.321")),
        tax_number: Some("214/5678/9012".to_string()),
    };
    invoice.issue_date = NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
    invoice.due_date = NaiveDate::from_ymd_opt(2026, 10, 12);
    invoice.service_period = Some((
        NaiveDate::from_ymd_opt(2026, 9, 21).unwrap(),
        NaiveDate::from_ymd_opt(2026, 9, 28).unwrap(),
    ));
    invoice.note = None;
    invoice.lines = vec![
        EInvoiceLine {
            name: "Dolmetscherleistung".to_string(),
            quantity: dec("13.1"),
            unit_net: dec("100"),
            line_net: dec("1310"),
            line_vat: Some(dec("248.90")),
            vat_rate: dec("19"),
            is_cost_passthrough: false,
            unit_code: "C62",
            exemption: None,
            discount: None,
            note: None,
            service_day: None,
            service_day_end: None,
        },
        EInvoiceLine {
            name: "Organisation der Behandlung".to_string(),
            quantity: dec("1"),
            unit_net: dec("2050"),
            line_net: dec("2050"),
            line_vat: Some(Decimal::ZERO),
            vat_rate: dec("0"),
            is_cost_passthrough: false,
            unit_code: "C62",
            exemption: None,
            discount: None,
            note: None,
            service_day: None,
            service_day_end: None,
        },
    ];
    invoice.total_gross = dec("3608.90");
    invoice.prepaid_amount = dec("1000");
    invoice.prepaid_invoices = vec![EInvoiceReference {
        number: "INV-2026-0002".to_string(),
        issue_date: NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(),
    }];
    invoice.prepayment_note = Some(
        "Abzüglich geleisteter Anzahlungen (§ 14 Abs. 5 Satz 2 UStG): Anzahlungsrechnung INV-2026-0002 vom 20.09.2026: 19 %: Netto 314,98 €, MwSt. 59,85 €, Brutto 374,83 €; 0 % (steuerbefreit): Netto 625,17 €, MwSt. 0,00 €, Brutto 625,17 €".to_string(),
    );
    invoice
}

pub(crate) fn sample_advance() -> EInvoice {
    let mut invoice = sample_final_with_advances();
    invoice.number = "INV-2026-0004".to_string();
    invoice.invoice_type = "advance".to_string();
    invoice.issue_date = NaiveDate::from_ymd_opt(2026, 9, 20).unwrap();
    invoice.due_date = NaiveDate::from_ymd_opt(2026, 10, 4);
    invoice.service_note =
        Some("Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)".to_string());
    invoice.lines = vec![
        EInvoiceLine {
            name: "Anzahlung Dolmetscherleistung".to_string(),
            note: None,
            service_day: None,
            service_day_end: None,
            quantity: Decimal::ONE,
            unit_net: dec("314.98"),
            line_net: dec("314.98"),
            line_vat: Some(dec("59.85")),
            vat_rate: dec("19"),
            is_cost_passthrough: false,
            unit_code: "C62",
            exemption: None,
            discount: None,
        },
        EInvoiceLine {
            name: "Anzahlung Organisation der Behandlung".to_string(),
            note: None,
            service_day: None,
            service_day_end: None,
            quantity: Decimal::ONE,
            unit_net: dec("625.17"),
            line_net: dec("625.17"),
            line_vat: Some(Decimal::ZERO),
            vat_rate: dec("0"),
            is_cost_passthrough: false,
            unit_code: "C62",
            exemption: None,
            discount: None,
        },
    ];
    invoice.total_gross = dec("1000");
    invoice.prepaid_amount = Decimal::ZERO;
    invoice.prepaid_invoices.clear();
    invoice.prepayment_note = None;
    invoice
}

pub(crate) fn sample_interim() -> EInvoice {
    let mut invoice = sample();
    invoice.number = "INV-2026-0005".to_string();
    invoice.invoice_type = "interim".to_string();
    invoice.note = None;
    invoice.lines[0].note = None;
    invoice.prepaid_amount = Decimal::ZERO;
    invoice.prepaid_invoices.clear();
    invoice.prepayment_note = None;
    invoice
}

pub(crate) fn sample_payer() -> EInvoice {
    let mut invoice = sample_interim();
    invoice.number = "INV-2026-0006".to_string();
    invoice.invoice_type = "final".to_string();
    invoice.buyer = EInvoiceParty {
        name: "Ivan Zahler".to_string(),
        address_line: Some("Kyivska 5".to_string()),
        postcode: Some("01001".to_string()),
        city: Some("Kyiv".to_string()),
        country_code: Some("UA".to_string()),
        ..EInvoiceParty::default()
    };
    invoice.seller.vat_id = None;
    invoice.seller.tax_number = Some("143/999/00001".to_string());
    invoice.lines[0].name = "Dolmetscherleistung".to_string();
    invoice.lines[1].name = "Durchlaufender Posten".to_string();
    invoice
}

pub(crate) fn sample_final_fully_prepaid() -> EInvoice {
    let mut invoice = sample_final_with_advances();
    invoice.number = "INV-2026-0008".to_string();
    invoice.prepaid_amount = invoice.total_gross;
    invoice.prepaid_invoices.push(EInvoiceReference {
        number: "INV-2026-0005".to_string(),
        issue_date: NaiveDate::from_ymd_opt(2026, 9, 25).unwrap(),
    });
    invoice
}

pub(crate) fn export_samples_for_external_validation() {
    let Ok(dir) = std::env::var("EINVOICE_SAMPLE_DIR") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    for invoice in [
        sample(),
        sample_exempt_only(),
        sample_final_with_advances(),
        sample_advance(),
        sample_interim(),
        sample_payer(),
        sample_concierge_cents(),
        sample_concierge_without_line_vat(),
        sample_final_fully_prepaid(),
        sample_discounted(),
        sample_closing_final(),
        {
            let mut dated = sample_discounted();
            dated.number = format!("{}-LINE-DAY", dated.number);
            dated.lines[0].service_day = NaiveDate::from_ymd_opt(2026, 9, 15);
            dated
        },
    ] {
        assert!(missing_requirements(&invoice).is_empty());
        let path = std::path::Path::new(&dir).join(format!("{}.xml", invoice.number));
        std::fs::write(path, build_cii_xml(&invoice)).unwrap();
    }
}
