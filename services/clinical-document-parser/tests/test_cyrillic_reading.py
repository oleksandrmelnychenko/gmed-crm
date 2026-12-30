"""Pages in letters the Latin model cannot spell, and pages that lie flat."""

from __future__ import annotations

import unittest

from app.cyrillic_reading import spelled_payload
from app.page_flatness import lies_flat
from app.page_words import PageWord, PageWords
from app.parser_lab_tables import _laboratory_date
from app.table_reader import read_tables


class _Image:
    """Stands for the pixels: a crop only has to have a size."""

    def __init__(self, height: int, width: int) -> None:
        self.shape = (height, width, 3)

    def __getitem__(self, area: tuple[slice, slice]) -> _Image:
        down, across = area
        return _Image(down.stop - down.start, across.stop - across.start)


def payload(texts: list[str]) -> dict[str, object]:
    return {"rec_texts": texts, "rec_scores": [0.9] * len(texts), "rec_boxes": [[10, 30 * row, 200, 30 * row + 20] for row in range(len(texts))]}


class CyrillicReadingTest(unittest.TestCase):
    def test_empty_boxes_are_spelled_and_numbers_stay(self) -> None:
        asked: list[int] = []

        def recognize(crops: list[object]) -> list[tuple[str, float]]:
            asked.append(len(crops))
            return list(zip(["Лейкоциты", "МСV", "Калий", "TTг"], [0.95] * 4, strict=True))

        found = spelled_payload(payload(["", "MCV", "Kaлий", "", "5,1", "3,9 - 9,8"]), _Image(400, 400), recognize)
        self.assertEqual(found["rec_texts"], ["Лейкоциты", "MCV", "Калий", "ТТг", "5,1", "3,9 - 9,8"])
        self.assertEqual(asked, [4])

    def test_a_latin_page_is_left_alone(self) -> None:
        page = payload(["Leukozyten", "5,1", "Tsd/µl", "3,9 - 9,8"])
        self.assertIs(spelled_payload(page, _Image(400, 400), lambda crops: self.fail("not asked for")), page)

    def test_russian_dates_of_the_sample(self) -> None:
        self.assertEqual(_laboratory_date("Дата рождения: 01.02.1980\nДата взятия материала: 16.05.2023"), "2023-05-16")
        self.assertEqual(_laboratory_date("Дата поступления: 09.07.2023"), "2023-07-09")
        self.assertIsNone(_laboratory_date("Дата взятия: 16.05.2023\nДата взятия: 17.05.2023"))
        self.assertIsNone(_laboratory_date("Дата рождения: 01.02.1980"))

    def test_units_and_short_names_in_mixed_letters(self) -> None:
        rows = [
            ("Мочевина", "29", "mr/an", "17 - 43"), ("AJIT", "24", "Ea/n", "<= 50"), ("Гемоглобин", "14,1", "r/дл", "13,5 - 17,5"),
            ("Калий", "4,4", "ммоль/л", "3,5 - 5,1"), ("ЛПИП", "95", "мг/дл", "< 116"),
        ]
        words = tuple(
            PageWord(text, left, 100 + 32 * number, left + 9 * len(text), 120 + 32 * number)
            for number, row in enumerate(rows) for left, text in zip((40, 300, 420, 560), row, strict=True)
        )
        found = [candidate.normalized for candidate in read_tables([PageWords(1, words)], "Дата взятия: 16.05.2023")]
        self.assertEqual([item["unit"] for item in found], ["мг/дл", "Ед/л", "г/дл", "ммоль/л", "мг/дл"])
        self.assertEqual(found[1]["analyte_name"], "АЛТ")
        # «ЛПИП» may be ЛПНП or ЛПВП: nobody decides that but the reader of the sheet.
        self.assertIn("laboratory_name_requires_confirmation", found[4]["review_reasons"])

    def test_units_of_both_engines_have_to_agree(self) -> None:
        def page(unit: str) -> tuple[PageWord, ...]:
            rows = [("Мочевина", "29", "мг/дл", "17 - 43"), ("Креатинин", "0,91", unit, "< 1,20"), ("Калий", "4,4", "ммоль/л", "3,5 - 5,1"), ("Натрий", "141", "ммоль/л", "135 - 145")]
            return tuple(
                PageWord(text, left, 100 + 32 * number, left + 9 * len(text), 120 + 32 * number)
                for number, row in enumerate(rows) for left, text in zip((40, 300, 420, 560), row, strict=True)
            )

        found = read_tables([PageWords(1, page("мг/л"), page("мг/дл"))], "Дата взятия: 16.05.2023")
        self.assertEqual([candidate.selected for candidate in found], [True, False, True, True])


class PageFlatnessTest(unittest.TestCase):
    @staticmethod
    def sheet(bend: float, lean: float = 0.0) -> list[list[float]]:
        return [
            [left, 40 * row + lean * left + bend * (left / 900) ** 2, left + 90, 40 * row + lean * left + bend * (left / 900) ** 2 + 20]
            for row in range(12) for left in (0, 250, 500, 900)
        ]

    def test_flat_and_leaning_sheets_are_read_as_they_lie(self) -> None:
        self.assertTrue(lies_flat(self.sheet(0)))
        self.assertTrue(lies_flat(self.sheet(0, lean=0.012)))
        self.assertTrue(lies_flat([]))

    def test_a_bent_sheet_is_flattened(self) -> None:
        self.assertFalse(lies_flat(self.sheet(26)))


if __name__ == "__main__":
    unittest.main()
