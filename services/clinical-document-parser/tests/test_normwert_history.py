"""Synthetic regressions; never store patient documents or real results here."""

from app.extraction_text import _layout_text_with_stream_numbers
from app.parser import parse_clinical_text


def row(name, norm, *cells):
    line = name.ljust(40) + norm.ljust(38)
    for cell in cells:
        line += cell.center(8) + " " * 4
    return line.rstrip()


def header(*dates):
    return "Testbezeichnung".ljust(40) + "Normwert".ljust(38) + "    ".join(dates)


def rows_of(*pages):
    draft = parse_clinical_text("\f".join("\n".join(page) for page in pages))
    assert draft.document_type == "laboratory_report"
    assert {c.target for c in draft.candidates} == {"lab_result"}
    return {(c.normalized["analyte_name"], c.normalized["unit"], c.normalized["measured_on"]): c.normalized for c in draft.candidates}


OLD, NEW = "2025-07-22", "2026-06-17"


def test_every_value_goes_to_the_date_it_stands_under():
    found = rows_of([
        header("17.06.26", "22.07.25"),
        "Beispielwerte",
        row("Erstwert", "17 - 47 (%)", "37.4", "41"),
        row("Erstwert", "1.1 - 3.2 (Tsd./µl)", "2.130", "2.570"),
        row("Nur damals", "0.62 - 1.11 (mg/l)", "", "0,83"),
        row("Nur jetzt", "70 - 150 (µg/dl)", "64 (-)"),
        row("Wert, Gesamt-", "64 - 83 (g/l)", "90", "95"),
        "* Es wird der aktuell gültige Normwert angezeigt.",
    ])
    assert len(found) == 8
    assert found["Erstwert", "%", OLD]["numeric_result"] == 41
    assert found["Erstwert", "Tsd./µl", NEW]["numeric_result"] == 2.13
    assert ("Nur damals", "mg/l", NEW) not in found and found["Nur damals", "mg/l", OLD]["numeric_result"] == 0.83
    assert ("Nur jetzt", "µg/dl", OLD) not in found and found["Nur jetzt", "µg/dl", NEW]["abnormal_flag"] == "low"
    assert found["Erstwert", "%", NEW]["panel"] == "Beispielwerte"
    # Today's norm says nothing certain about an older result.
    assert found["Wert, Gesamt", "g/l", NEW]["abnormal_flag"] == "high"
    assert found["Wert, Gesamt", "g/l", OLD]["abnormal_flag"] == "unknown"


def test_remarks_on_the_last_page_belong_to_all_pages():
    found = rows_of(
        [header("17.06.26", "22.07.25"), row("Hormon", "10.6 - 19.4 (pmol/l)", "*3", "*2"), row("Botenstoff", "<= 5.9", "*4")],
        [header("17.06.26", "22.07.25"), row("Anderes", "3 - 12 (µmol/l)", "9,41"), "", "*2", "22.25 (+)", "", "*3", "20.11 (+)", "", "*4", "<2.0 ng/l"],
    )
    assert (found["Hormon", "pmol/l", NEW]["result_text"], found["Hormon", "pmol/l", NEW]["abnormal_flag"]) == ("20.11", "high")
    assert found["Hormon", "pmol/l", OLD]["result_text"] == "22.25"
    assert found["Botenstoff", "ng/l", NEW]["comparator"] == "<"


def test_norms_by_age_or_target_are_shown_but_not_calculated_with():
    found = rows_of([
        header("17.06.26"),
        row("Altersabhängig", "< 40J.: 0,21-1,72 ng/ml  40-", "9.81"),
        row("Zielwert", "Zielwerte (nach Leitlini", "85"),
        row("Ohne Norm", "ng/ml", "0.29"),
    ])
    assert found["Altersabhängig", "ng/ml", NEW]["abnormal_flag"] == "unknown"
    assert found["Zielwert", None, NEW]["reference_text"] == "Zielwerte (nach Leitlini"
    assert found["Ohne Norm", "ng/ml", NEW]["reference_text"] is None


def test_equal_numbers_in_two_columns_are_no_kerning_split():
    layout = "Wert A      4.8         4.8\nWert B      5.5         5.7"
    assert _layout_text_with_stream_numbers(layout, "Wert A 4.84.8\nWert B 5.75.5") == layout
    assert _layout_text_with_stream_numbers("Wert 1 72.4", "Wert 172.4x\n") is None
