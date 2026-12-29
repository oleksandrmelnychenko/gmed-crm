from datetime import date

from app.naming import suggest_document_name


def test_builds_kardio_name_from_document_metadata() -> None:
    suggestion = suggest_document_name(
        extracted_text="""
        Klinikum rechts der Isar
        Klinik für Kardiologie
        Arztbrief vom 11.11.2020
        Prof. Dr. med. A. Smidt
        Patient: J. Smith
        """,
        original_filename="scan-001.pdf",
        art="report",
        category="medical",
        is_medical=True,
        patient_name="J. Smith",
    )

    assert suggestion.specialty_code == "KARDIO"
    assert suggestion.document_type == "Arztbrief"
    assert suggestion.document_date == date(2020, 11, 11)
    assert suggestion.category == "medical_kardio"
    assert suggestion.auto_name == (
        "KARDIO-Arztbrief vom 11.11.2020-Prof. Dr. med. A. Smidt, "
        "Klinikum rechts der Isar-J. Smith"
    )


def test_uses_specific_surgical_specialty_before_parent_specialty() -> None:
    suggestion = suggest_document_name(
        extracted_text="Klinik für Kardiochirurgie\nOP-Bericht\nDatum 04.06.2026",
        original_filename="document.pdf",
        art="uploaded_document",
        category="medical",
        is_medical=True,
        patient_name="Anna Müller",
    )

    assert suggestion.specialty_code == "KARDCH"
    assert suggestion.document_type == "OP-Bericht"
    assert suggestion.auto_name.startswith("KARDCH-OP-Bericht vom 04.06.2026")


def test_does_not_use_birth_date_as_document_date() -> None:
    suggestion = suggest_document_name(
        extracted_text="Patient: Anna Müller\nGeburtsdatum: 03.02.1985\nLaborbefund",
        original_filename="labor.pdf",
        art="report",
        category="lab_analysis",
        is_medical=True,
        patient_name="Anna Müller",
    )

    assert suggestion.specialty_code == "LAB"
    assert suggestion.document_date is None
    assert "03.02.1985" not in suggestion.auto_name


def test_financial_document_uses_fin_prefix_without_medical_claim() -> None:
    suggestion = suggest_document_name(
        extracted_text="Rechnung Nr. 123\nDatum: 12.08.2026",
        original_filename="invoice.pdf",
        art="patient_invoice_upload",
        category="invoice",
        is_medical=False,
        patient_name="Max Mustermann",
    )

    assert suggestion.specialty_code == "FIN"
    assert suggestion.document_type == "Rechnung"
    assert suggestion.is_medical is False
    assert suggestion.auto_name == "FIN-Rechnung vom 12.08.2026-Max Mustermann"


def test_supports_the_complete_medical_specialty_abbreviation_catalog() -> None:
    cases = {
        "GASTRO": "Gastroenterologie",
        "ONKO": "Onkologie",
        "KARDIO": "Kardiologie",
        "KARDCH": "Kardiochirurgie",
        "DERMA": "Dermatologie",
        "DERMCH": "Dermatologische Chirurgie",
        "RAD": "Radiologie MRT Befund",
        "LAB": "Laborbefund",
        "HISTO/PATHO": "Histologischer Befund",
        "NEURO": "Neurologie",
        "NEURCH": "Neurochirurgie",
        "CHIR": "Chirurgie",
        "GYN": "Gynäkologie",
        "GYNCH": "Gynäkologische Chirurgie",
        "AUGE": "Ophthalmologie",
        "AUGCH": "Augenchirurgie",
        "HÄMAT": "Hämatologie",
        "URO": "Urologie",
        "UROCH": "Urologische Chirurgie",
        "SCHLAF": "Schlaflabor",
        "ENDO": "Endokrinologie",
        "ENDOCH": "Endokrine Chirurgie",
        "VASK": "Gefäßchirurgie",
        "ORTHOL": "Orthopädie",
        "UNFAL": "Unfallchirurgie",
        "MKG": "Mund-Kiefer-Gesichtschirurgie",
        "DENT": "Zahnarzt Zahnmedizin",
        "KFO": "Kieferorthopädie",
        "PLASTCHIR": "Plastische Chirurgie",
        "PÄD": "Kinderheilkunde Pädiatrie",
        "PHYSIO/REHA": "Physiotherapie Rehabilitation",
        "HNO": "Hals-Nasen-Ohren-Heilkunde",
        "INFEKT": "Infektiologie",
        "ANA": "Anästhesie",
        "NEPHRO": "Nephrologie",
        "PSYCH": "Psychiatrie",
        "PNEUMO/RESP": "Pneumologie Lungenarzt",
        "PROKTO": "Proktologie",
        "RHEUM": "Rheumatologie",
        "GER": "Geriatrie",
        "ALLMED": "Allgemeinmedizin Hausarzt",
    }

    for expected_code, specialty_text in cases.items():
        suggestion = suggest_document_name(
            extracted_text=f"{specialty_text}\nBefund",
            original_filename="scan.pdf",
            art="report",
            category="medical",
            is_medical=True,
            patient_name="Test Patient",
        )
        assert suggestion.specialty_code == expected_code, specialty_text


def test_selected_specialty_category_controls_name_with_sparse_ocr_text() -> None:
    cases = {
        "medical_onko": "ONKO",
        "medical_patho_histo": "HISTO/PATHO",
        "medical_radiology": "RAD",
        "medical_hamat": "HÄMAT",
        "medical_pneumo_resp": "PNEUMO/RESP",
        "medical_allmed": "ALLMED",
    }

    for category, expected_code in cases.items():
        suggestion = suggest_document_name(
            extracted_text="Befund\nDatum: 23.08.2026",
            original_filename="scan.pdf",
            art="Befund",
            category=category,
            is_medical=True,
            patient_name="Test Patient",
        )
        assert suggestion.specialty_code == expected_code
        assert suggestion.category == category
        assert suggestion.auto_name.startswith(f"{expected_code}-Befund vom 23.08.2026")


def test_laboratory_reports_without_befund_word_are_marked_medical_lab() -> None:
    samples = [
        "SYNLAB MVZ München\nTestbezeichnung  Normwert  12.05.2026\nHämoglobin 14,1 g/dl",
        "LADR Zentrallabor\nLaborwerte\nLeukozyten 6,2 G/l",
        "amedes genetics\nBlutbild\nErythrozyten 4,8 T/l",
        "Klinische Chemie\nParameter  Einheit  Referenzbereich\nCRP 0,4 mg/dl",
        "Лабораторный анализ\nАнализ крови\nГемоглобин 135 г/л",
        "Клінічна лабораторія\nАналіз крові\nЕритроцити 4,6",
    ]

    for text in samples:
        suggestion = suggest_document_name(
            extracted_text=text,
            original_filename="download.pdf",
            art="document",
            category="other",
            is_medical=False,
            patient_name="Test Patient",
        )
        assert suggestion.specialty_code == "LAB", text
        assert suggestion.category == "medical_lab", text
        assert suggestion.is_medical is True, text


def test_other_specialty_letters_mentioning_blutbild_keep_their_specialty() -> None:
    suggestion = suggest_document_name(
        extracted_text="Klinik für Neurologie\nArztbrief\nBlutbild und Laborwerte unauffällig",
        original_filename="brief.pdf",
        art="report",
        category="other",
        is_medical=False,
        patient_name="Test Patient",
    )
    assert suggestion.specialty_code == "NEURO"
    assert suggestion.category == "medical_neuro"
    assert suggestion.is_medical is True


def _date_of(text: str) -> date | None:
    return suggest_document_name(
        extracted_text=text,
        original_filename="scan.pdf",
        art="uploaded_document",
        category=None,
        is_medical=False,
        patient_name=None,
    ).document_date


def test_document_date_prefers_the_day_of_issue() -> None:
    cases = {
        # Laboratory head, two-digit years, no sampling date.
        "LABOR MUSTERSTADT\nProbenentnahme: keine Angabe\nEingangsdatum: 18.04.23 14:45 Uhr\nAusgangsdatum: 19.04.23\nEndbefund": date(2023, 4, 19),
        # Labels in one column, values in the next.
        "Eingangsdatum:\nAusgangsdatum:\n18.04.23 14:45 Uhr\n": date(2023, 4, 18),
        "Klinikum Musterstadt\nMünchen, den 12.03.2024\nBehandlung vom 01.02.2024 bis 05.02.2024": date(2024, 3, 12),
        "Musterstadt, 12. März 2024\nSehr geehrte Kollegin": date(2024, 3, 12),
        "Medical Report\nDate: March 5, 2024": date(2024, 3, 5),
        "Клиника\nДата: 5 марта 2024": date(2024, 3, 5),
        "Praxis Muster\nMRT des Kopfes vom 07.10.2026": date(2026, 10, 7),
        "Stationärer Aufenthalt vom 01.02.2024 bis 05.02.2024": date(2024, 2, 5),
        "Befund vom 03.05.2024\nVoraufnahme vom 01.02.2020": date(2024, 5, 3),
        # The day of printing is not the day of the document.
        "Testbezeichnung Normwert 13.02.23\nHämoglobin 13.5 - 17.5 15.1\nSeite 1/2 Ausdruck vom 15.02.2023": date(2023, 2, 13),
        # No label at all: the newest date of the head.
        "Verlauf Labor\nLeukozyten 01.02.2022 03.03.2023 04.04.2024": date(2024, 4, 4),
    }
    for text, expected in cases.items():
        assert _date_of(text) == expected, text


def test_birth_and_validity_dates_are_never_the_document_date() -> None:
    for text in (
        "Patient: Muster, geb. 03.02.1985\nLaborbefund",
        "Muster, Anna *03.02.1985\nBefund",
        "Geb.-Datum: 03.02.1985\nBefund",
        "Geburtsdatum\n03.02.1985\nLaborbefund",
        "Date of birth 03.02.1995\nReport",
        "Дата рождения: 03.02.1995\nЗаключение",
        "Muster, geb. 03.02.1995\nDatum: 03.02.1995",
        "Gültig bis 01.05.2024",
        "Befund ohne Datum, Tel. 089 54308-0, Ref 13.5-17.5",
    ):
        assert _date_of(text) is None, text
    assert _date_of("Muster, Anna, geb. 03.02.1985, Datum: 04.05.2024") == date(2024, 5, 4)


def test_the_type_is_only_recognized_from_the_text() -> None:
    suggestion = suggest_document_name(
        extracted_text="Guten Tag",
        original_filename="Urlaub Fotos.pdf",
        art="uploaded_document",
        category=None,
        is_medical=False,
        patient_name=None,
    )
    assert suggestion.recognized_type is None


def test_laboratory_date_falls_back_to_the_receipt_of_the_sample() -> None:
    from app.parser import parse_clinical_text

    sheet = """Probenentnahme:\t{sample}
Eingangsdatum:\t19.04.23 14:45 Uhr
Ausgangsdatum:\t21.04.23
Untersuchung\tErgebnis Einheit\tRef. Bereich
GROSSES BLUTBILD
Erythrozyten\t4.8\t/pl\t4.5-5.9
Leukozyten\t5.4\t/nl\t3.5-9.8
"""

    def dates(sample: str) -> set[str | None]:
        rows = [c for c in parse_clinical_text(sheet.format(sample=sample)).candidates if c.target == "lab_result"]
        assert len(rows) == 2
        return {row.normalized["measured_on"] for row in rows}

    assert dates("keine Angabe") == {"2023-04-19"}
    assert dates("18.04.23 08:10 Uhr") == {"2023-04-18"}


def test_a_page_without_its_header_line_takes_the_date_of_the_sheet() -> None:
    from collections import Counter

    from app.parser import parse_clinical_text

    first = "\n".join((
        "Blutbild",
        "Erythrozyten\t4.54 - 5.77 (Mio./μl)\t5.02",
        "Hämoglobin\t13.5 - 17.5 (g/dl)\t15.1",
        "Leukozyten\t3.9 - 9.8 (Tsd./μl)\t5.3",
        "Thrombozyten\t146 - 328 (Tsd./μl)\t214",
        "Seite 1/2\tAusdruck vom 15.02.2023",
    ))

    def second(dates: str, values: tuple[str, str]) -> str:
        rows = (("Testbezeichnung", "Normwert", dates), ("Triglyceride", "<= 150 (mg/dl)", values[0]),
                ("Ferritin", "68 - 434 (ng/ml)", values[1]))
        return "\n".join(f"{name:<32}{norm:<28}{value}" for name, norm, value in rows)

    def read(page: str) -> Counter[tuple[int | None, str | None]]:
        return Counter(
            (row.source.page, row.normalized["measured_on"])
            for row in parse_clinical_text(f"{first}\f{page}").candidates
            if row.target == "lab_result"
        )

    assert read(second("13.02.23", ("120", "170.32"))) == {(1, "2023-02-13"): 4, (2, "2023-02-13"): 2}
    pages = [
        row.source.page
        for row in parse_clinical_text(f"{first}\f{second('13.02.23', ('120', '170.32'))}").candidates
        if row.target == "lab_result"
    ]
    assert pages == [1, 1, 1, 1, 2, 2]
    # With several dates nothing tells which one the first page belongs to.
    several = read(second("13.02.23      20.03.23", ("120           130", "170.32        180.1")))
    assert not any(page == 1 and measured_on for page, measured_on in several)
