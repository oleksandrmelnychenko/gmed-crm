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
