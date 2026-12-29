from app.lab_coverage import unread_laboratory_rows
from app.parser import parse_clinical_text

TABLE = "\n".join((
    "Blutbild",
    "Erythrozyten\t4.54 - 5.77 (Mio./μl)\t5.02",
    "Hämoglobin\t13.5 - 17.5 (g/dl)\t15.1",
    "Leukozyten\t3.9 - 9.8 (Tsd./μl)\t5.3",
    "Thrombozyten\t146 - 328 (Tsd./μl)\t214",
))


def test_a_table_without_any_date_is_proposed_without_a_date() -> None:
    draft = parse_clinical_text(TABLE)
    rows = [row for row in draft.candidates if row.target == "lab_result"]
    assert len(rows) == 4
    assert all(row.normalized["measured_on"] is None and not row.selected for row in rows)
    assert all("laboratory_date_requires_confirmation" in row.normalized["review_reasons"] for row in rows)
    assert not any("not taken over" in warning for warning in draft.warnings)


def test_rows_without_a_proposal_are_named_by_page() -> None:
    draft = parse_clinical_text(TABLE)
    read = [row for row in draft.candidates if row.normalized.get("analyte_name") != "Leukozyten"]
    assert unread_laboratory_rows(TABLE, read) == {1: ["Leukozyten  3.9 - 9.8 (Tsd./μl)  5.3"]}


def test_prose_and_reference_notes_are_not_laboratory_rows() -> None:
    text = "\n".join((
        "HbA1c\t< 5.7\t(< 39 mmol/mol)\tKein Diabetes mellitus",
        "5.7 - 6.5\t(39 - < 48 mmol/mol)\tGraubereich",
        "HbA1c-Zielwertkorridor für Typ 2-Diabetes: 6.5 - 7.5 (47.5 - 58.5 mmol/mol)",
        "Kontrolle in 3 - 6 Monaten empfohlen",
        "Aufenthalt vom 01.02.2024 - 05.02.2024 Zimmer 12",
        "Telefon 089 54308 - 0",
    ))
    assert unread_laboratory_rows(text, []) == {}


def _sheet(*rows: tuple[str, str, str]) -> str:
    return "\n".join(f"{name:<40}{norm:<30}{value}" for name, norm, value in (("Testbezeichnung", "Normwert", "13.02.23"), *rows))


def test_ticks_and_arrows_beside_a_row_are_not_part_of_it() -> None:
    draft = parse_clinical_text(_sheet(
        ("Enzyme", "", ""),
        ("1 Cholesterin", "<= 200 (mg/dl)", "209 (+)"),
        ("√ GOT (ASAT)", "<= 50 (U/l)", "19"),
        ("√", "", ""),
        ("-.> AP (Alkalische Phosphatase)", "40 - 130 (U/l)", "122"),
        ("V CHE (Cholinesterase)", "4620 - 11500 (U/l)", "6488"),
        ("V 25-OH-Vitamin D", "30 - 100 (ng/ml)", "I 36.8"),
    ))
    rows = [row.normalized for row in draft.candidates if row.target == "lab_result"]
    assert [(row["panel"], row["analyte_name"], row["result_text"]) for row in rows] == [
        ("Enzyme", "Cholesterin", "209"),
        ("Enzyme", "GOT (ASAT)", "19"),
        ("Enzyme", "AP (Alkalische Phosphatase)", "122"),
        ("Enzyme", "CHE (Cholinesterase)", "6488"),
        ("Enzyme", "25-OH-Vitamin D", "36.8"),
    ]
    assert rows[-1]["abnormal_flag"] == "normal" and not rows[-1]["review_reasons"]


def test_a_leading_v_stays_on_a_sheet_without_ticks() -> None:
    from app.parser_lab_tables import without_margin_marks

    assert without_margin_marks("V CHE") == "V CHE"
    assert without_margin_marks("17-OH-Progesteron") == "17-OH-Progesteron"
    assert without_margin_marks("2 h Glucose") == "2 h Glucose"


def test_the_relative_blood_count_is_its_own_section() -> None:
    text = TABLE + "\nDifferenzial Blutbild relativ\nMonozyten\t4 - 12 (%)\t6"
    rows = {row.normalized["analyte_name"]: row.normalized["panel"] for row in parse_clinical_text(text).candidates if row.target == "lab_result"}
    assert rows["Monozyten"] == "Differenzial Blutbild relativ"
