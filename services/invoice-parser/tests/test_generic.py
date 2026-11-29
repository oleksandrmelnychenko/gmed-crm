from app.extraction import extract_document
from invoice_parser.parser import parse_invoice


def parse(text):
    return parse_invoice(extract_document(text.encode(), "text/plain"), [])


def test_scan_style_invoice_with_explicit_vat_and_unlabelled_net():
    result = parse("""Demo GmbH | Musterweg 1
Rechnung Nr.: RE 2030-015
Datum: 10.05.2030
Fälligkeitsdatum: 24.05.2030
Beispielleistung EUR 100,00
EUR 100,00
+ 19% MWSt EUR 19,00
Gesamtsumme EUR 119,00
""")
    assert result["fields"] == {"supplier_name": "Demo GmbH", "external_invoice_number": "RE 2030-015", "invoice_date": "2030-05-10", "due_date": "2030-05-24", "amount_net": "100.00", "amount_vat": "19.00", "amount_gross": "119.00", "currency": "EUR"}
    assert "amount_net_derived_from_totals" in result["warnings"]
    assert result["requires_review"] is True


def test_multi_page_combined_number_date_and_vat_percentage():
    result = parse("""Beispiel AG · Kundenservice
Rechnung
Rechn. Nr. / Datum: 987654321 / 05.06.2030
Auftrag Nr. 111111 vom 01.01.2020
\f
Beleg: 987654321 / 05.06.2030
Nettobetrag 50,00
Umsatzsteuer 19,00 % 9,50
Endbetrag 59,50
Zahlungsbedingung: Bis zum 15.06.2030 ohne Abzug
in EUR
""")
    assert result["fields"]["external_invoice_number"] == "987654321"
    assert result["fields"]["invoice_date"] == "2030-06-05"
    assert result["fields"]["due_date"] == "2030-06-15"
    assert result["fields"]["amount_vat"] == "9.50"
    assert "totals_mismatch" not in result["warnings"]


def test_repeated_invoice_headers_and_tax_base_are_not_double_counted():
    result = parse("""Demo GmbH, Testweg 1         Datum 16.06.2030
Rechnungsnummer 11 2222 3333 4444
Summe Betrag 100,00 €
+19 % USt. auf 100,00 €       19,00 €
Rechnungsbetrag 119,00 €
Den Betrag buchen wir am 29.06.2030 ab.
\f
Datum 16.06.2030
Rechnungsnummer 11 2222 3333 4444
""")
    fields = result["fields"]
    assert fields["external_invoice_number"] == "11222233334444"
    assert fields["amount_net"] == "100.00"
    assert fields["amount_vat"] == "19.00"
    assert fields["amount_gross"] == "119.00"
    assert fields["due_date"] is None  # collection date is not a stated due date


def test_reverse_charge_requires_tax_review_and_relative_due_date_is_disclosed():
    result = parse("""Example GmbH, Musterweg 1
Musterstadt, 15. April 2030
Rechnung Nr. DEMO-100
Total * € 42,50
Reverse-Charge-Verfahren. Zahlbar innert 30 Tagen.
""")
    assert result["fields"]["invoice_date"] == "2030-04-15"
    assert result["fields"]["amount_gross"] == "42.50"
    assert result["fields"]["amount_net"] is None
    assert result["fields"]["amount_vat"] is None
    assert result["fields"]["due_date"] == "2030-05-15"
    assert result["field_sources"]["due_date"]["method"] == "invoice_date_plus_days"
    assert "tax_treatment_requires_review" in result["warnings"]


def test_conflicting_invoice_numbers_totals_and_currencies_stay_empty():
    result = parse("""Rechnung Nr. A-1
Rechnung Nr. B-2
Gesamtbetrag EUR 100,00
Gesamtbetrag CHF 200,00
""")
    assert result["fields"]["external_invoice_number"] is None
    assert result["fields"]["amount_gross"] is None
    assert result["fields"]["currency"] is None
    assert "invalid_or_ambiguous_external_invoice_number" in result["warnings"]
    assert "invalid_or_ambiguous_currency" in result["warnings"]


def test_arbitrary_numbers_and_multiple_letterhead_entities_are_not_guessed():
    result = parse("""Sender GmbH
Recipient GmbH
Rechnung Nr. TEST-55
Kundennummer 99999
Beispielposition 19,00 EUR
Datum: 31.02.2030
""")
    assert result["fields"]["supplier_name"] is None
    assert result["fields"]["invoice_date"] is None
    assert result["fields"]["amount_gross"] is None
    assert "invalid_or_ambiguous_supplier_name" in result["warnings"]


def test_supplier_excludes_service_heading_prefix_and_deduplicates_same_entity():
    result = parse("Demo GmbH\nRechnung Nr. DEMO-22\nLeistungen der Demo GmbH\nRechnungsbetrag 10,00 EUR")
    assert result["fields"]["supplier_name"] == "Demo GmbH"
    assert "invalid_or_ambiguous_supplier_name" not in result["warnings"]


def test_english_rental_invoice_labels_decimal_dot_and_split_legal_name():
    result = parse("""Sixt GmbH & Co.
Autovermietung KG
INVOICE (COPY)
Document: 9504815592/00/M/00/N
Pullach, 02.04.2024
Subtotal 397.11 EUR
A1 VAT 19.00% 75.45 EUR
Final amount 472.56 EUR
""")
    assert result["document_kind"] == "invoice"
    assert result["fields"] == {
        "supplier_name": "Sixt GmbH & Co. Autovermietung KG",
        "external_invoice_number": "9504815592/00/M/00/N",
        "invoice_date": "2024-04-02",
        "due_date": None,
        "amount_net": "397.11",
        "amount_vat": "75.45",
        "amount_gross": "472.56",
        "currency": "EUR",
    }


def test_receipt_number_two_digit_date_and_tax_breakdown_are_supported():
    result = parse("""Kanne Cafe GmbH
RECHNUNG
Beleg-Nr. 0252
Datum 26.05.26 09:52 Uhr
Zu zahlen EUR 2,40
MwSt-Summe 19.00% 0,34
Nettosumme MwSt 19.00% 1,76
MwSt-Summe 7.00% 0,02
Nettosumme MwSt 7.00% 0,28
""")
    assert result["fields"]["external_invoice_number"] == "0252"
    assert result["fields"]["invoice_date"] == "2026-05-26"
    assert result["fields"]["amount_gross"] == "2.40"
    assert result["fields"]["amount_net"] == "2.04"
    assert result["fields"]["amount_vat"] == "0.36"
    assert "amount_net_aggregated_from_tax_breakdown" in result["warnings"]
    assert "amount_vat_aggregated_from_tax_breakdown" in result["warnings"]


def test_parking_receipt_belegsnr_uses_letterhead_supplier_and_reads_vat():
    result = parse("""Anlage zur Rechnung Nr.:
www.operngarage.de
Münchner Hochgaragen GmbH
Fürstenrieder Str. 285
81377 München
089/581089

CRC Funcnal 08294/010608511188455
BelegsNr 124955/0603/603 27.04.26 16:11
10100 Ausv. Parkticket 4,00 EUR A
27.04.26 15:10 - 27.04.26 16:11
Gesamtbetrag 4,00 EUR
Kredit Mastercard 4,00 EUR
MUSt. 19,9O % 0,64 EUR
MUEHOGA GmbH Operngarage
Max-Joseph-Platz 4
80539 Muenchen
""")
    assert result["document_kind"] == "receipt"
    assert result["fields"] == {
        "supplier_name": "Münchner Hochgaragen GmbH",
        "external_invoice_number": "124955/0603/603",
        "invoice_date": "2026-04-27",
        "due_date": None,
        "amount_net": "3.36",
        "amount_vat": "0.64",
        "amount_gross": "4.00",
        "currency": "EUR",
    }
    assert "amount_net_derived_from_totals" in result["warnings"]
    assert "document_kind_receipt" in result["warnings"]


def test_inclusive_parenthesized_vat_summary_is_read_from_hp_invoice():
    result = parse("""HP Instant Ink
Tinten-Lieferservice
Rechnung
Abrechnungsdatum: 04.12.24
Rechnungsdatum: 05.12.24
RECHNUNGSNUMMER
IIDEDN1026554478
Gesamtsumme: 4,99 €
Inklusive MwSt (19%): 0,80 €
Zwischensumme ohne MwSt: 4,19 €
© 2024 HP Development Company, L.P.
HP Deutschland GmbH | Herrenberger Str. 140 | 71034 Böblingen | Deutschland
""")
    assert result["document_kind"] == "invoice"
    assert result["fields"] == {
        "supplier_name": "HP Deutschland GmbH",
        "external_invoice_number": "IIDEDN1026554478",
        "invoice_date": "2024-12-05",
        "due_date": None,
        "amount_net": "4.19",
        "amount_vat": "0.80",
        "amount_gross": "4.99",
        "currency": "EUR",
    }


def test_mixed_medical_services_and_taxable_materials_are_reconciled_for_review():
    result = parse("""Demo Klinik GmbH
München, 8. September 2030
Rechnungsnummer: R-2030-330 (Bitte mit angeben)
Datum Ziffer Leistung / Begründung Anzahl Faktor Betrag
08.09.30 1 Beratung 1 3,5 16,32 €
5 Untersuchung 1 3,5 16,32 €
252 Injektion 6 3,5 48,96 €
- Demo Material 1 194,32 €
530 Dokumentation 1 3,5 714 €
davon ärztliche Leistungen: 88,74 €
davon Sach-/Materialkosten: 194,32 €
zzgl. 19% USt.: 36,92 €
Gesamtbetrag: 319,98 €
Gemäß § 12 der GOÄ wird diese Rechnung bei Erhalt zur Zahlung fällig.
Bitte überweisen Sie den Rechnungsbetrag binnen 14 Tage auf folgendes Bankkonto.
""")
    assert result["fields"] == {
        "supplier_name": "Demo Klinik GmbH",
        "external_invoice_number": "R-2030-330",
        "invoice_date": "2030-09-08",
        "due_date": "2030-09-22",
        "amount_net": "283.06",
        "amount_vat": "36.92",
        "amount_gross": "319.98",
        "currency": "EUR",
    }
    assert result["tax_breakdown"] == [
        {
            "category": None,
            "label": "Sach-/Materialkosten",
            "rate": "19",
            "base": "194.32",
            "amount": "36.92",
        },
        {
            "category": None,
            "label": "ärztliche Leistungen",
            "rate": None,
            "base": "88.74",
            "amount": None,
        },
    ]
    assert "mixed_tax_treatment_requires_review" in result["warnings"]
    assert "amount_net_derived_from_totals" in result["warnings"]
    assert "line_item_amount_recovered_from_subtotal" in result["warnings"]
    assert [(item["position"], item["price_subtotal"]) for item in result["line_items"]] == [
        ("1", "16.32"),
        ("5", "16.32"),
        ("252", "48.96"),
        ("-", "194.32"),
        ("530", "7.14"),
    ]
    assert result["line_items"][-1]["amount_source"] == "subtotal_reconciliation"
    assert "line_items_total_mismatch" not in result["warnings"]
    assert result["payment"]["terms"] == [
        "Gemäß § 12 der GOÄ wird diese Rechnung bei Erhalt zur Zahlung fällig.",
        "Bitte überweisen Sie den Rechnungsbetrag binnen 14 Tage auf folgendes Bankkonto.",
    ]
    assert result["field_sources"]["due_date"] == {
        "method": "invoice_date_plus_days",
        "days": 14,
        "text": "Bitte überweisen Sie den Rechnungsbetrag binnen 14 Tage auf folgendes Bankkonto.",
    }
    assert "due_date_calculated_from_invoice_date" in result["warnings"]


def test_cost_estimate_is_parsed_but_explicitly_classified_for_review():
    result = parse("""TUM Universitätsklinikum
München, den 06.05.2025
vorläufige Kostenschätzung Nr. 2025-309
Gesamtbetrag: 20.000,00 €
""")
    assert result["document_kind"] == "cost_estimate"
    assert result["fields"]["supplier_name"] == "TUM Universitätsklinikum"
    assert result["fields"]["external_invoice_number"] == "2025-309"
    assert result["fields"]["invoice_date"] == "2025-05-06"
    assert result["fields"]["amount_gross"] == "20000.00"
    assert "document_kind_cost_estimate" in result["warnings"]


def test_invoice_number_wins_over_embedded_card_receipt_number():
    result = parse("""MCLINIC Muenchen
KUNDENBELEG
Beleg-Nr. 0252
Rechnungs-Nr.: 26063 Pat Nr: 998
Rechnungsdatum: 03.07.26
Rechnungsbetrag: EUR 155,26
""")
    assert result["document_kind"] == "invoice"
    assert result["fields"]["external_invoice_number"] == "26063"
    assert result["fields"]["amount_gross"] == "155.26"


def test_formal_invoice_letterhead_wins_over_a_card_receipt_cover_page():
    result = parse("""KUNDENBELEG
Diabetes Hormon- u. Stoffwechselzentrum
Sonnenstraße 24-26
Betrag 1.681,44 EUR
12.03.2026
\f
DHSZ am Isarklinikum
Endokrinologie/Diabetologie
Sonnenstraße 24-26
80331 München
Rechnung
Rechnung-Nr.: 2026 6487
Rechnungsdatum: 12.03.2026
\f
Rechnungsbetrag: 1.681,44 EUR
""")
    assert result["fields"]["supplier_name"] == "DHSZ am Isarklinikum"
    assert result["fields"]["external_invoice_number"] == "20266487"
    assert result["fields"]["invoice_date"] == "2026-03-12"
    assert result["fields"]["amount_gross"] == "1681.44"


def test_receipt_without_invoice_word_is_detected_from_explicit_total_label():
    result = parse("""Wittelsbacher Apotheke
24.09.2026 54280
Gesamter Zahlbetrag EUR 15,27
MwSt 19% aus 15,27 2,44
""")
    assert result["document_kind"] == "receipt"
    assert result["fields"]["amount_gross"] == "15.27"
    assert result["fields"]["amount_vat"] == "2.44"


def test_ocr_variants_for_estimate_number_liquidation_date_and_transfer_total():
    estimate = parse("""TUM Klinikum
München, den 06.05.2025
vorlaufige Kostenschatzung Nr. 2025-309 geplante Abteilung: SPORT
Gesamtbetrag: 20.000,00 EUR
""")
    assert estimate["fields"]["external_invoice_number"] == "2025-309"

    liquidation = parse("""Dr. Meindl u. Partner Verrechnungsstelle GmbH
2604732 Liquidation vom 06.11.2024 für
Rechnungssumme, EUR: 400,00 EUR
""")
    assert liquidation["fields"]["invoice_date"] == "2024-11-06"

    transfer = parse("""PRIVATPRAXIS NEUBIBERG
Rechnung Nr. 2026-02-08-I-031-de
zu iiberweisender GESAMTBETRAG EUR 1.650,26
""")
    assert transfer["fields"]["amount_gross"] == "1650.26"


def test_ocr_ascii_medical_brand_and_parenthesized_payment_note():
    result = parse("""Frauendarzte Funf Hofe
07.03.2026
Rechnungsnummer: 70187/26 (Bei Uberweisung bitte unbedingt angeben!)
Rechnungsbetrag: 227.32 EUR
""")
    assert result["fields"]["supplier_name"] == "Frauendarzte Funf Hofe"
    assert result["fields"]["external_invoice_number"] == "70187/26"


def test_medical_subtotal_plus_expenses_is_not_misclassified_as_net_and_vat():
    result = parse("""PRIVATPRAXIS NEUBIBERG
Rechnung Nr. 2026-02-08-I-031-de
Zwischensumme EUR 600,00
Auslagen EUR 1.050,26
zu überweisender GESAMTBETRAG EUR 1.650,26
""")
    assert result["fields"]["amount_gross"] == "1650.26"
    assert result["fields"]["amount_net"] is None
    assert result["fields"]["amount_vat"] is None
    assert "amount_vat_derived_from_totals" not in result["warnings"]


def test_aggregate_vat_and_net_summaries_do_not_double_count_per_rate_lines():
    result = parse("""Demo GmbH
Rechnung Nr. R-2030-500
Datum: 10.05.2030
Nettosumme MwSt 7% 100,00 EUR
Nettosumme MwSt 19% 100,00 EUR
Nettobetrag 200,00 EUR
7% MwSt. 7,00 EUR
19% MwSt. 19,00 EUR
MwSt-Summe 26,00 EUR
Gesamtbetrag 226,00 EUR
""")
    assert result["fields"]["amount_net"] == "200.00"
    assert result["fields"]["amount_vat"] == "26.00"
    assert result["fields"]["amount_gross"] == "226.00"
    assert "amount_net_aggregated_from_tax_breakdown" not in result["warnings"]
    assert "amount_vat_aggregated_from_tax_breakdown" not in result["warnings"]
    assert "totals_mismatch" not in result["warnings"]

    steuer = parse("""Demo GmbH
Rechnung Nr. R-2030-501
Datum: 10.05.2030
7% MwSt. 7,00 EUR
19% MwSt. 19,00 EUR
Steuerbetrag gesamt 26,00 EUR
Gesamtbetrag 226,00 EUR
""")
    assert steuer["fields"]["amount_vat"] == "26.00"
    assert steuer["fields"]["amount_net"] == "200.00"


def test_equal_amounts_across_distinct_vat_rates_are_summed_not_collapsed():
    result = parse("""Demo GmbH
Rechnung Nr. R-2030-502
Datum: 10.05.2030
Nettosumme MwSt 7% 100,00 EUR
Nettosumme MwSt 19% 100,00 EUR
7% MwSt. 7,00 EUR
19% MwSt. 7,00 EUR
Gesamtbetrag 214,00 EUR
""")
    assert result["fields"]["amount_net"] == "200.00"
    assert result["fields"]["amount_vat"] == "14.00"
    assert result["fields"]["amount_gross"] == "214.00"
    assert "amount_net_aggregated_from_tax_breakdown" in result["warnings"]
    assert "amount_vat_aggregated_from_tax_breakdown" in result["warnings"]
    assert "totals_mismatch" not in result["warnings"]


def test_derived_net_never_becomes_negative_when_vat_exceeds_gross():
    result = parse("""Demo GmbH
Rechnung Nr. R-2030-503
Datum: 10.05.2030
MwSt-Summe 25,00 EUR
Gesamtbetrag 10,00 EUR
""")
    assert result["fields"]["amount_gross"] == "10.00"
    assert result["fields"]["amount_vat"] == "25.00"
    assert result["fields"]["amount_net"] is None
    assert "amount_net_derived_from_totals" not in result["warnings"]


def test_negative_gross_total_after_equals_or_colon_preserves_minus_sign():
    for line in ["Gesamtbetrag = -50,00 EUR", "Gesamtbetrag: -50,00 EUR", "Gesamtbetrag -50,00 EUR"]:
        result = parse(f"""Demo GmbH
Rechnung Nr. R-2030-504
Datum: 10.05.2030
{line}
""")
        assert result["fields"]["amount_gross"] == "-50.00", line
