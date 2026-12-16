"""A lab form prints an empty ``Diagnose:`` field above its result table.

Synthetic sheet: the layout follows a real form, every name and value is made up.
"""

from app.parser import parse_clinical_text

HEADER = "Endbefund\tSeite: 1 / 2\nUntersuchung\tErgebnis Einheit\tRef. Bereich\n"
TABLE = (
    "Materialien\n"
    "Vorhandene Materialien:\tEDTA, Serum\n"
    "Hämatologie\n"
    "GROSSES BLUTBILD\n"
    "Erythrozyten\t4.9\t/pl\t4.5-5.9\n"
    "Hämoglobin\t14.1\tg/dl\t13.5-17.5\n"
    "Klinische Chemie\n"
    "GOT (AST)\t↑ 77\tU/I\t<50\n"
    "GFR\t↓ 68.5\tml/min\t>90.0\n"
    "Zur Diabetesabklärung Bewertung zusammen mit der venösen Plasmaglucose\n"
)


def _labels(draft, target):
    return [item.value for item in draft.candidates if item.target == target]


def _results(draft):
    return {
        item.normalized["analyte_name"]: item.normalized
        for item in draft.candidates
        if item.target == "lab_result"
    }


def test_blank_diagnosis_field_does_not_turn_the_lab_table_into_diagnoses():
    draft = parse_clinical_text(HEADER + "Diagnose:\n" + TABLE)
    assert _labels(draft, "diagnosis") == []
    assert draft.document_type == "laboratory_report"
    assert {"Erythrozyten", "Hämoglobin"} <= set(_results(draft))


def test_flagged_results_are_read_with_their_arrow():
    results = _results(parse_clinical_text(HEADER + "Diagnose:\n" + TABLE))
    assert results["GOT (AST)"]["numeric_result"] == 77
    assert results["GOT (AST)"]["abnormal_flag"] == "high"
    assert results["GFR"]["numeric_result"] == 68.5
    assert results["GFR"]["abnormal_flag"] == "low"


def test_a_filled_diagnosis_field_above_the_table_is_kept():
    for field in ("Diagnose: Diabetes mellitus Typ 2\n", "Diagnose:\nDiabetes mellitus Typ 2\n"):
        draft = parse_clinical_text(HEADER + field + TABLE)
        assert _labels(draft, "diagnosis") == ["Diabetes mellitus Typ 2"]


def test_numbers_inside_a_diagnosis_do_not_end_the_section():
    draft = parse_clinical_text(
        "Diagnosen:\nDiabetes mellitus Typ 2, HbA1c 7.4 %\nMammakarzinom pT2 N0\tICD C50.9\nHypertonie\n"
    )
    assert len(_labels(draft, "diagnosis")) == 3


def test_page_header_and_cost_sheet_are_not_results():
    draft = parse_clinical_text(
        HEADER
        + "Diagnose:\n"
        + TABLE
        + "\fB5\tTelefon (030) 12345 - 0\t100000000\n"
        + "Untersuchung\tErgebnis Einheit\tRef. Bereich\n"
        + "TSH basal\t0.80\tmU/l\t0.35-4.94\n"
        + "\fVeranlasste Laborkosten im Auftrag\n"
        + "EBM32.2\tEBM32.3\n"
        + "Punkte in diesem Auftrag\t117\t0\n"
        + "32057\tGlukose\t32058\tBilirubin ges.\n"
    )
    assert set(_results(draft)) == {"Erythrozyten", "Hämoglobin", "GOT (AST)", "GFR", "TSH basal"}
