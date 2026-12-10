"""Practice lab printouts: 'Testbezeichnung | Normwert | <date>' sheets.

All names, addresses, values and dates are synthetic. The layout mirrors an
Office-exported practice sheet: a practice header with a letter-spaced phone
line, blue panel headings, the unit inside the Normwert cell, dot decimals
with three fractional digits, and footnote markers in the result column.
"""

from app.extraction import _extract_native_page_text, _normalize_extracted_text
from app.parser import parse_clinical_text


LAYOUT_PAGE = """\
   Praxis:  Dr. med. A. Musterfrau
            FA Innere Medizin, Notfallmedizin, Labordiagnostik
            Beispielstr. 12
            Te     l      .      :            0      3      0      /      1      2            3      4      5

 Patient:

Testbezeichnung                             Normwert                              03.02.26
Blutbild
Leukozyten                                  4 - 10.4 (Tsd./µl)                        6.1
Differential Blutbild absolut
neutrophile Granulozyten                    2 - 7.5 (Tsd./µl)                       4.120
eosinophile Granulozyten                    <= 0.4 (Tsd./µl)                        0.050
Seite      1/2                                               Ausdruck vom   05.02.2026"""

STREAM_PAGE = """\
Praxis:Dr. med. A. Musterfrau
FA Innere Medizin, Notfallmedizin, Labordiagnostik
Beispielstr . 12
Tel.: 030/12 345
Patient:
Normwert 03.02.26Testbezeichnung
Blutbild
4 - 10.4 (Tsd./µl) 6.1Leukozyten
Differential Blutbild absolut
2 - 7.5 (Tsd./µl) 4.120neutrophile Granulozyten
<= 0.4 (Tsd./µl) 0.050eosinophile Granulozyten
Ausdruck vom 05.02.20261/2Seite"""


class DualModePage:
    def __init__(self, layout: str, stream: str) -> None:
        self.layout = layout
        self.stream = stream

    def extract_text(self, *, extraction_mode: str | None = None) -> str:
        return self.layout if extraction_mode == "layout" else self.stream


def test_layout_text_is_kept_when_the_stream_only_glues_cells() -> None:
    text = _extract_native_page_text(DualModePage(LAYOUT_PAGE, STREAM_PAGE))

    assert "neutrophile Granulozyten                    2 - 7.5 (Tsd./μl)" in text
    assert "Seite      1/2" in text
    # The letter-spaced phone line takes the stream's spacing, not a guess.
    assert "            Tel.: 030/12 345" in text
    assert "0      3      0" not in text


def test_kerning_split_inside_one_line_takes_the_stream_line() -> None:
    layout = "Größe       1 72.4 cm\nGewicht     80 kg"
    stream = "Größe 172.4 cm\nGewicht 80 kg"

    assert _extract_native_page_text(DualModePage(layout, stream)) == (
        "Größe 172.4 cm\nGewicht     80 kg"
    )


def test_kerning_split_across_reordered_columns_keeps_the_stream_text() -> None:
    layout = "Größe   1 72.4 cm      Gewicht   80 kg"
    stream = "Gewicht 80 kg Größe 172.4 cm"

    assert _extract_native_page_text(DualModePage(layout, stream)) == stream


def test_mismapped_office_ligatures_are_restored() -> None:
    assert _normalize_extracted_text("LabordiagnosƟk, Noƞallmedizin, Thyreoidea-sƟmulierend") == (
        "Labordiagnostik, Notfallmedizin, Thyreoidea-stimulierend"
    )


PAGE_ONE = """\
   Praxis:  Dr. med. A. Musterfrau
            Beispielstr. 12

 Patient:

Testbezeichnung                             Normwert                              03.02.26
Blutbild
MCHC                                        32 - 36 (g/dl)                         31.2 (-)
Differential Blutbild absolut
neutrophile Granulozyten                    2 - 7.5 (Tsd./µl)                       4.120
eosinophile Granulozyten                    <= 0.4 (Tsd./µl)                        0.050
Monozyten                                   0.4 - 1.3 (Tsd./µl)                     0.610
Gerinnung
INR (internat. normal. ratio)               <= 1.2 (keine Einheit)                   1.05
Nierenwerte
Kreatinin                                   <= 0.9 (mg/dl)                           0.7
Cystatin C                                  0.61 - 0.95 (mg/L)                       0,71
Diabetologie
HbA1c (IFCC)                                <= 39 (mmol/mol Hb)                       35
Seite      1/2                                               Ausdruck vom   05.02.2026"""

PAGE_TWO = """\
 Patient:

Testbezeichnung                          Normwert                            03.02.26
Pankreas
Lipase                                   <= 60 (U/l)                            41
Eisenstoffwechsel
Ferritin                                 <= 400 (ng/ml)                        1.250
Entzündungsparameter
CRP                                      <= 5 (mg/L)                           <0.240
Herzparameter
Troponin                                 <= 0.4 (ng/mL)                        <0.05
Antikörper
Immunglobulin G                          7 - 16 (g/l)                          10.42
EBV-CA IgM-Ak (LIA)                      <= 0.5                                 *1
EBV-CA IgG-Ak (LIA)                      <= 0.8                                 *2

*1
<0.4 Index

*2
1.6 Index

Seite    2/2                                               Ausdruck vom   05.02.2026"""


def _rows() -> dict[str, dict]:
    draft = parse_clinical_text(PAGE_ONE + "\n\f\n" + PAGE_TWO)
    assert draft.document_type == "laboratory_report"
    rows = {
        candidate.normalized["analyte_name"]: candidate.normalized
        for candidate in draft.candidates
        if candidate.target == "lab_result"
    }
    assert len(rows) == 15
    assert {row["measured_on"] for row in rows.values()} == {"2026-02-03"}
    return rows


def test_three_decimal_results_follow_the_reference_decimal_separator() -> None:
    rows = _rows()

    assert rows["neutrophile Granulozyten"]["numeric_result"] == 4.12
    assert rows["neutrophile Granulozyten"]["abnormal_flag"] == "normal"
    assert rows["eosinophile Granulozyten"]["numeric_result"] == 0.05
    assert rows["Monozyten"]["numeric_result"] == 0.61
    assert rows["CRP"]["numeric_result"] == 0.24
    assert rows["CRP"]["comparator"] == "<"
    assert rows["Cystatin C"]["numeric_result"] == 0.71
    # No decimal evidence in '<= 400': never guess, ask the reviewer.
    assert rows["Ferritin"]["auto_select"] is False
    assert "laboratory_number_format_requires_confirmation" in rows["Ferritin"]["review_reasons"]


def test_panel_headings_of_the_practice_sheet_are_recognized() -> None:
    rows = _rows()

    assert rows["Kreatinin"]["panel"] == "Nierenwerte"
    assert rows["Lipase"]["panel"] == "Pankreas"
    assert rows["Ferritin"]["panel"] == "Eisenstoffwechsel"
    assert rows["CRP"]["panel"] == "Entzündungsparameter"
    assert rows["Troponin"]["panel"] == "Herzparameter"
    assert rows["Immunglobulin G"]["panel"] == "Antikörper"


def test_units_inside_the_normwert_cell() -> None:
    rows = _rows()

    assert rows["HbA1c (IFCC)"]["unit"] == "mmol/mol Hb"
    assert rows["HbA1c (IFCC)"]["reference_text"] == "<= 39"
    assert rows["INR (internat. normal. ratio)"]["unit"] is None
    assert rows["INR (internat. normal. ratio)"]["reference_text"] == "<= 1.2"
    assert rows["MCHC"]["abnormal_flag"] == "low"


def test_footnote_markers_take_the_footnote_result() -> None:
    rows = _rows()
    igm = rows["EBV-CA IgM-Ak (LIA)"]
    igg = rows["EBV-CA IgG-Ak (LIA)"]

    assert (igm["result_text"], igm["comparator"], igm["unit"], igm["reference_text"]) == (
        "<0.4",
        "<",
        "Index",
        "<= 0.5",
    )
    assert (igg["result_text"], igg["numeric_result"], igg["abnormal_flag"]) == (
        "1.6",
        1.6,
        "high",
    )


def test_ocr_litre_read_as_capital_i_keeps_the_canonical_unit() -> None:
    draft = parse_clinical_text(
        "Testbezeichnung    Normwert            03.02.26\n"
        "Leberwerte\n"
        "AP (Alkalische Phosphatase)    54 - 254 (U/I)    86\n"
    )
    row = next(c.normalized for c in draft.candidates if c.target == "lab_result")

    assert (row["unit"], row["reference_text"], row["numeric_result"]) == ("U/l", "54 - 254", 86.0)


def test_footnote_marker_without_footnote_is_not_read_from_the_reference() -> None:
    draft = parse_clinical_text(
        "Testbezeichnung    Normwert            03.02.26\n"
        "Antikörper\n"
        "EBV-CA IgM-Ak (LIA)    <= 0.5    *1\n"
    )
    row = next(c.normalized for c in draft.candidates if c.target == "lab_result")

    assert (row["result_text"], row["reference_text"], row["auto_select"]) == ("*1", "<= 0.5", False)


def test_split_header_with_the_date_before_normwert_keeps_value_first_rows() -> None:
    draft = parse_clinical_text(
        "Testbezeichnung\n07.01.26\nNormwert\n"
        "Serologie\n"
        "EBV-CA IgM-Ak\t<0,5\t<0,8\n"
    )
    row = next(c.normalized for c in draft.candidates if c.target == "lab_result")

    assert (row["result_text"], row["reference_text"]) == ("<0,5", "< 0,8")


def test_ocr_table_rule_and_missing_comparator_space_in_the_normwert_cell() -> None:
    draft = parse_clinical_text(
        "Testbezeichnung\tNormwert\t03.02.26\n"
        "Lipide\n"
        "Cholesterin, Gesamt\t<=210 (mg/dl)\t176\n"
        "Eiweiß-Elektrophorese\n"
        "alpha-1-Globulin\t|2.9 - 4.9 (%)\t3.4\n"
    )
    rows = {c.normalized["analyte_name"]: c.normalized for c in draft.candidates if c.target == "lab_result"}

    assert (rows["Cholesterin, Gesamt"]["reference_text"], rows["Cholesterin, Gesamt"]["unit"]) == ("<= 210", "mg/dl")
    assert (rows["alpha-1-Globulin"]["reference_text"], rows["alpha-1-Globulin"]["unit"]) == ("2.9 - 4.9", "%")
