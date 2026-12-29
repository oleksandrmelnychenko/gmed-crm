"""The table reader knows no form: the same results come from every order of columns."""

from __future__ import annotations

import itertools
import json
import unittest
from dataclasses import asdict

from app.extraction_runner import _deserialize_result
from app.extraction_text import _make_result
from app.page_words import PageWord, PageWords
from app.parser import parse_clinical_text
from app.table_reader import better_reading, read_tables

ROWS = [
    ("Leukozyten", "6,2", "Tsd/µl", "3,9 - 9,8"),
    ("Kalium", "5,6", "mmol/l", "3,5 - 5,1"),
    ("Kreatinin", "0,91", "mg/dl", "< 1,20"),
    ("25-OH-Vitamin D", "29,1", "ng/ml", "30,0 - 100,0"),
    ("HbA1c", "5,4", "%", "< 5,7"),
]
PLACES = {"name": 0, "result": 1, "unit": 2, "norm": 3}


def word(text: str, left: float, top: float) -> PageWord:
    return PageWord(text, left, top, left + 9 * len(text), top + 20)


def page(rows: list[list[str]], *, columns: tuple[float, ...] = (40, 300, 520, 740, 900), slope: float = 0.0, top: float = 200) -> tuple[PageWord, ...]:
    return tuple(
        word(text, columns[index], top + number * 32 + slope * columns[index])
        for number, row in enumerate(rows) for index, text in enumerate(row) if text
    )


def read(words: tuple[PageWord, ...], text: str = "Entnahmedatum: 13.05.2025", second: tuple[PageWord, ...] = ()) -> list[dict[str, object]]:
    return [{**candidate.normalized, "selected": candidate.selected} for candidate in read_tables([PageWords(1, words, second)], text)]


class TableReaderTest(unittest.TestCase):
    def test_every_order_of_columns_gives_the_same_results(self) -> None:
        for order in itertools.permutations(("result", "unit", "norm")):
            with self.subTest(order=order):
                rows = [[row[PLACES[column]] for column in ("name", *order)] for row in ROWS]
                found = read(page(rows))
                self.assertEqual(
                    [(item["analyte_name"], item["result_text"], item["unit"], item["reference_text"], item["measured_on"]) for item in found],
                    [(name, result, unit, norm, "2025-05-13") for name, result, unit, norm in ROWS],
                )
                self.assertTrue(all(item["selected"] for item in found))

    def test_powers_and_cyrillic_units_are_no_numbers(self) -> None:
        rows = [["Лейкоциты", "6,2", "10^9/л", "3,9 - 9,8"], ["Erythrocytes", "5.02", "10^12/L", "4.3 - 5.8"], ["Глюкоза", "5,1", "ммоль/л", "3,9 - 6,1"], ["Тромбоциты", "248", "×10⁹/л", "150 - 400"]]
        found = read(page(rows))
        self.assertEqual([(item["result_text"], item["unit"]) for item in found], [(row[1], row[2]) for row in rows])
        self.assertTrue(all(item["selected"] for item in found))

    def test_a_crooked_sheet_and_an_address_with_numbers(self) -> None:
        rows = [["Musterweg 12, 12345 Musterstadt", "030 1234567"], ["Blutbild"], *[list(row) for row in ROWS]]
        found = read(page(rows, slope=0.018))
        self.assertEqual([item["analyte_name"] for item in found], [row[0] for row in ROWS])
        self.assertEqual({item["panel"] for item in found}, {"Blutbild"})

    def test_several_dates_keep_empty_cells_under_their_day(self) -> None:
        rows = [["Untersuchung", "Normwert", "Einheit", "12.05.2024", "13.05.2025"]]
        rows += [[name, norm, unit, "" if index == 1 else result, result if index != 2 else ""] for index, (name, result, unit, norm) in enumerate(ROWS)]
        found = read(page(rows), text="")
        days = {(item["analyte_name"], item["measured_on"]) for item in found}
        self.assertIn(("Kalium", "2025-05-13"), days)
        self.assertNotIn(("Kalium", "2024-05-12"), days)
        self.assertIn(("Kreatinin", "2024-05-12"), days)
        self.assertNotIn(("Kreatinin", "2025-05-13"), days)

    def test_dates_hold_for_the_following_pages_with_the_same_columns(self) -> None:
        head = [["Untersuchung", "Normwert", "Einheit", "12.05.2024", "13.05.2025"]]
        body = [[name, norm, unit, result, result] for name, result, unit, norm in ROWS]
        found = read_tables([PageWords(1, page(head + body)), PageWords(2, page(body))], "\f")
        self.assertEqual({candidate.normalized["measured_on"] for candidate in found if candidate.source.page == 2}, {"2024-05-12", "2025-05-13"})

    def test_a_lost_dash_and_a_misread_unit(self) -> None:
        rows = [list(row) for row in ROWS]
        rows[0] = ["Leukozyten", "6,2", "Tsd/pl", "3,99,8"]
        rows[1] = ["Kalium", "4,6", "mmol/I", "3, 55, 1"]
        rows[4] = ["HbA1c", "5,4", "8", "< 5,7"]
        found = read(page(rows))
        self.assertEqual((found[0]["reference_text"], found[0]["unit"]), ("3,9 - 9,8", "Tsd/µl"))
        self.assertEqual((found[1]["reference_text"], found[1]["unit"]), ("3,5 - 5,1", "mmol/l"))
        # A figure in the column of the units is no unit: somebody has to look.
        self.assertIn("laboratory_unit_requires_confirmation", found[4]["review_reasons"])
        self.assertFalse(found[4]["selected"])

    def test_a_number_the_second_engine_reads_otherwise_is_not_ticked(self) -> None:
        rows = [list(row) for row in ROWS]
        other = [list(row) for row in ROWS]
        other[1][1] = "3,6"
        found = read(page(rows), second=page(other))
        self.assertEqual([item["selected"] for item in found], [True, False, True, True, True])
        self.assertIn("laboratory_number_requires_confirmation", found[1]["review_reasons"])

    def test_names_only_the_second_engine_can_spell(self) -> None:
        names = ["Лейкоциты", "Калий", "Креатинин", "Витамин D (25-OH)", "HbA1c"]
        second = page([[name, *row[1:]] for name, row in zip(names, ROWS, strict=True)])
        first = tuple(
            PageWord("", item.left, item.top, item.right, item.bottom) if any("а" <= letter <= "я" for letter in item.text) else item
            for item in second
        )
        found = read(first, text="", second=second)
        self.assertEqual([item["analyte_name"] for item in found], names)
        self.assertEqual([item["result_text"] for item in found], [row[1] for row in ROWS])

    def test_a_mark_against_the_norm_asks_for_a_look(self) -> None:
        rows = [[name, result, "", unit, norm] for name, result, unit, norm in ROWS]
        rows[1][2] = "+"
        rows[0][2] = "+"
        found = read(page(rows))
        self.assertTrue(found[1]["selected"])
        self.assertIn("laboratory_mark_contradicts_reference", found[0]["review_reasons"])

    def test_prose_with_numbers_is_no_table(self) -> None:
        lines = [["Der Patient nimmt seit 14 Tagen 5 mg Ramipril."], ["Kontrolle in 3 Monaten, RR 140/90."], ["Gewicht 82 kg bei 178 cm."]]
        self.assertEqual(read(page(lines * 3)), [])

    def test_known_sheets_keep_their_rules(self) -> None:
        table = read_tables([PageWords(1, page([list(row) for row in ROWS]))], "Entnahmedatum: 13.05.2025")
        known = [candidate.model_copy(deep=True) for candidate in table]
        self.assertEqual([id(candidate) for candidate in better_reading(known, table)], [id(candidate) for candidate in known])
        guessed = [candidate.model_copy(deep=True) for candidate in (*table, *table)]
        for candidate in guessed[: len(table)]:
            candidate.normalized["analyte_name"] = f"{candidate.normalized['analyte_name']} {candidate.normalized['reference_text']}"
        self.assertEqual(better_reading(guessed, table), table)

    def test_without_places_nothing_changes(self) -> None:
        text = "Laborbefund vom 13.05.2025\n" + "\n".join("\t".join(row) for row in ROWS)
        plain, empty = (
            [candidate.model_dump(exclude={"id"}) for candidate in draft.candidates]
            for draft in (parse_clinical_text(text), parse_clinical_text(text, ()))
        )
        self.assertTrue(plain)
        self.assertEqual(plain, empty)

    def test_places_pass_the_isolated_process_but_not_the_metadata(self) -> None:
        result = _make_result("x", 1, (), (PageWords(1, page([list(ROWS[0])]), page([list(ROWS[1])])),))
        payload = json.loads(json.dumps({"text": result.text, "metadata": asdict(result.metadata), "page_words": [asdict(item) for item in result.page_words]}))
        self.assertNotIn("Leukozyten", json.dumps(payload["metadata"]))
        self.assertEqual(_deserialize_result(payload).page_words, result.page_words)


if __name__ == "__main__":
    unittest.main()
