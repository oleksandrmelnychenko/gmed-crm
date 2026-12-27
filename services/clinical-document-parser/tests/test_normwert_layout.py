"""Synthetic regressions; never store patient documents or real results here."""

from app.extraction_paddle import _outcome_from_paddle_results
from app.normwert_layout import normwert_page_text
from app.parser import parse_clinical_text

NEW, OLD = "2026-06-17", "2025-07-22"
NAME, NORM, FIRST, SECOND = 100, 320, 512, 576


def box(text, left, top, width=None):
    return text, (left, top, left + (width or len(text) * 7), top + 22)


def centred(text, column, top):
    width = len(text) * 7
    return box(text, column + 32 - width // 2, top)


SHEET = [
    ("Erstwert", "17 - 47 (%)", "37.4", "41"),
    ("Nur damals", "0.62 - 1.11 (mg/l)", "", "0,83"),
    ("Nur jetzt", "<= 60 (U/l)", "32", ""),
    ("Zweitwert", "Zielwerte (nach Leitlinie X)", "85", "111"),
    ("Hormon", "10.6 - 19.4 (pmol/l)", "*2", "*1"),
]
EXPECTED = {
    ("Erstwert", NEW): "37.4", ("Erstwert", OLD): "41",
    ("Nur damals", OLD): "0,83", ("Nur jetzt", NEW): "32",
    ("Zweitwert", NEW): "85", ("Zweitwert", OLD): "111",
    ("Hormon", NEW): "20.11", ("Hormon", OLD): "22.25",
}


def scan(*, slant=0.0, header=None, extra=()):
    cells = list(header or [
        box("Testbezeichnung", NAME, 77), box("Normwert", NORM, 77),
        # Printed so close that both dates are found as one box, or a little lower.
        box("17.06.26 22.07.25", FIRST, 81, 128),
    ])
    top = 100
    for name, norm, new, old in SHEET:
        cells += [box(name, NAME, top), box(norm, NORM, top, 178 if len(norm) > 25 else None)]
        cells += [centred(text, column, top) for text, column in ((new, FIRST), (old, SECOND)) if text]
        top += 23
    cells += [*extra, box("*Es wird der aktuell gültige Normwert angezeigt. Andere Normwerte können gelten.", NAME, top + 40, 580)]
    cells += [box("*1", NAME, top + 80), box("22.25 (+)", NAME, top + 110), box("*2", NAME, top + 140), box("20.11 (+)", NAME, top + 170)]
    # Down a slanted page everything moves to the left, and rows sink.
    moved = [
        (text, [round(a - b * slant), round(b + a * slant), round(c - b * slant), round(d + a * slant)])
        for text, (a, b, c, d) in cells
    ]
    return _outcome_from_paddle_results([{
        "rec_texts": [text for text, _ in moved],
        "rec_scores": [0.98] * len(moved),
        "rec_boxes": [place for _, place in moved],
    }]).text


def results(text):
    draft = parse_clinical_text(text)
    return {
        (c.normalized["analyte_name"], c.normalized["measured_on"]): c.normalized["result_text"]
        for c in draft.candidates
    }, draft


def test_a_scan_keeps_every_value_under_its_date():
    found, draft = results(scan())
    assert found == EXPECTED
    assert len(draft.candidates) == len(EXPECTED)


def test_a_slightly_slanted_scan_is_read_the_same():
    for slant in (0.012, -0.012):
        assert results(scan(slant=slant))[0] == EXPECTED


def test_shapes_of_brackets_and_litres_in_a_scan():
    header = [box("Testbezeichnung", NAME, 77), box("Normwert", NORM, 77), box("17.06.26", FIRST, 77, 64)]
    cells = [*header]
    for index, (name, norm) in enumerate([("A-Wert", "35 -52 (g/1}"), ("B-Wert", "<=50 (U/I)"), ("C-Wert", "0.25 - 5 (uUl/ml)"), ("D-Wert", "1.8 - 6.2 (Tsd./μ1)")]):
        cells += [box(name, NAME, 100 + index * 23), box(norm, NORM, 100 + index * 23), centred("4", FIRST, 100 + index * 23)]
    text = _outcome_from_paddle_results([{
        "rec_texts": [cell[0] for cell in cells], "rec_scores": [0.9] * len(cells), "rec_boxes": [list(cell[1]) for cell in cells],
    }]).text
    rows = {c.normalized["analyte_name"]: c.normalized for c in parse_clinical_text(text).candidates}
    assert [rows[f"{letter}-Wert"]["unit"] for letter in "ABCD"] == ["g/l", "U/l", "uUI/ml", "Tsd./μl"]
    assert rows["A-Wert"]["reference_text"] == "35 - 52" and rows["B-Wert"]["reference_text"] == "<= 50"


def test_values_without_a_certain_date_get_none():
    # A result far from both dates: the page is not taken apart by guessing.
    found, draft = results(scan(extra=[box("Drittwert", NAME, 215), box("1 - 9 (g/l)", NORM, 215), box("7.7", 760, 215)]))
    assert draft.candidates
    assert {date for _, date in found} == {None}
    assert not any(c.selected or c.normalized["auto_select"] for c in draft.candidates)
    assert all("laboratory_date_requires_confirmation" in c.normalized["review_reasons"] for c in draft.candidates)


class TextPage:
    def __init__(self, glyphs):
        self.glyphs = glyphs

    def count_chars(self):
        return len(self.glyphs)

    def get_text_range(self, index, count):
        return self.glyphs[index][0]

    def get_charbox(self, index, loose=False):
        return self.glyphs[index][1]


class Page:
    """Letters drawn column by column, the dates a hair apart."""

    def __init__(self):
        self.glyphs = []
        columns = [[("Testbezeichnung", 72)], [("Normwert", 205)], [("17.06.26", 318)], [("22.07.25", 357)]]
        for name, norm, new, old in SHEET:
            for column, text, left in ((0, name, 72), (1, norm, 205), (2, new, 318), (3, old, 357)):
                columns[column].append((text, left + (18 - len(text) * 1.95 if column > 1 else 0)))
        for column in columns:
            for line, (text, left) in enumerate(column):
                self.write(text, left, 700 - line * 14)
        for line, text in enumerate(["* Es wird der Normwert angezeigt.", "*1", "22.25 (+)", "*2", "20.11 (+)"]):
            self.write(text, 72, 600 - line * 14)

    def write(self, text, left, bottom):
        for index, character in enumerate(text):
            start = left + index * 3.9
            self.glyphs.append((character, (start, bottom, start + 3.8, bottom + 9)))

    def get_height(self):
        return 842

    def get_textpage(self):
        return TextPage(self.glyphs)


def test_a_printed_page_is_read_by_the_place_of_its_letters():
    text = normwert_page_text(Page())
    assert text is not None
    assert results(text)[0] == EXPECTED
