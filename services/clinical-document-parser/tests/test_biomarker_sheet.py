"""Synthetic regressions; never store patient documents or real results here."""

from app.parser import parse_clinical_text

HEADER = "Biomarker" + " " * 70 + "Result" + " " * 22 + "Units" + " " * 25 + "Reference range"


def row(name, result, unit="", reference="", mark=False):
    line = name.ljust(62) + ("!" if mark else " ") + " " * 16 + result
    line = line.ljust(109) + unit
    return (line.ljust(135) + reference).rstrip()


def aside(text):
    return " " * 140 + text


def page(collected, *lines, panel="Example Blood Test (Venous)"):
    return "\n".join([
        "Example Pathology Limited", "LABORATORY RESULTS -", "Name:", "DOB:",
        f"Sample collection time:       {collected}", f"Received in lab at:           {collected}", "",
        HEADER, "", " " * 60 + panel, *lines, "",
        "This report is automated and has not been reviewed by a qualified physician.",
    ])


def labs(*pages):
    draft = parse_clinical_text("\f".join(pages))
    assert draft.document_type == "laboratory_report"
    assert {c.target for c in draft.candidates} == {"lab_result"}
    return draft, {(c.normalized["analyte_name"], c.normalized["measured_on"]): c.normalized for c in draft.candidates}


def test_each_page_keeps_its_own_collection_date():
    _, found = labs(
        page("11/12/2023 11:00:59", row("Marker A (Venous)", "5.0", "g/L", "4 - 6")),
        page(
            "22/12/2025 09:45:14",
            row("Marker A (Venous)*", "5.5", "g/L", "4 - 6"),
            aside("Please note new reference range"), aside("from 11.11.2025"),
        ),
    )
    assert set(found) == {("Marker A", "2023-12-11"), ("Marker A", "2025-12-22")}
    later = found["Marker A", "2025-12-22"]
    assert later["reference_text"] == "4 - 6"
    assert later["interpretation_note"] == "Please note new reference range from 11.11.2025"
    assert later["laboratory_name"] == "Example Pathology Limited"


def test_a_day_that_could_be_a_month_asks_for_confirmation():
    draft, _ = labs(page("11/12/2023 11:00:59", row("Marker A", "5.0", "g/L", "4 - 6")))
    assert "laboratory_date_requires_confirmation" in draft.candidates[0].normalized["review_reasons"]


def test_values_units_and_marks():
    _, found = labs(page(
        "22/12/2025 09:45:14",
        row("Three decimals", "1.379", "mU/L", "0.55 - 4.78"),
        row("Below", "44", "U/L", "46 - 116", mark=True),
        row("Limit", "> 0.85", "g/L", "0 - 0.3", mark=True),
        row("Without unit", "0.57", "", "", mark=True),
        row("Mark disagrees", "5", "g/L", "4 - 6", mark=True),
        row("Long name of a marker", "325", "g/L", "320 - 360"),
        "(LNM)",
    ))
    day = "2025-12-22"
    assert found["Three decimals", day]["numeric_result"] == 1.379
    assert found["Below", day]["abnormal_flag"] == "low"
    assert (found["Limit", day]["result_text"], found["Limit", day]["comparator"], found["Limit", day]["abnormal_flag"]) == (">0.85", ">", "abnormal")
    assert found["Without unit", day]["unit"] is None
    assert "laboratory_marker_reference_conflict" in found["Mark disagrees", day]["review_reasons"]
    assert found["Long name of a marker (LNM)", day]["numeric_result"] == 325


def test_tall_norm_cells_stay_with_their_row():
    _, found = labs(page(
        "22/12/2025 09:45:14",
        aside("Low risk <5.18"), "",
        row("First", "4.33", "mmol/L", "Moderate risk 5.18 - 6.19"), "",
        aside("High risk =>6.22"),
        aside("Normal: < 1.70"), "", aside("Borderline: 1.70-2.25"),
        row("Second", "0.74", "mmol/L"),
        aside("High: 2.26-5.64"), "", aside("Very high: >5.65"),
        aside("0.79 - 1.69"),
        row("Third", "1.27", "g/L"),
        aside("Please note updated reference"), aside("ranges commencing 30/08/2024"),
        aside("Males: 0 - 146.1"),
        row("Fourth", "150.98", "pmol/L", mark=True),
    ))
    day = "2025-12-22"
    assert found["First", day]["reference_text"] == "Low risk <5.18 Moderate risk 5.18 - 6.19 High risk =>6.22"
    # Groups of risk are no norm: nothing is called low or high by them.
    assert (found["First", day]["reference_low"], found["First", day]["abnormal_flag"]) == (None, "unknown")
    assert found["Second", day]["reference_text"] == "Normal: < 1.70 Borderline: 1.70-2.25 High: 2.26-5.64 Very high: >5.65"
    assert (found["Third", day]["reference_text"], found["Third", day]["abnormal_flag"]) == ("0.79 - 1.69", "normal")
    assert (found["Fourth", day]["reference_high"], found["Fourth", day]["abnormal_flag"]) == (146.1, "high")
