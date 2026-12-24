"""Synthetic regressions; never store patient documents or real results here."""

import pytest

from app.cumulative_sheet import _only_pairing
from app.extraction import _outcome_from_paddle_results
from app.parser import parse_clinical_text

PITCH = 14
NAMES = [
    ("Beispielwert", "1,0-9,0", "mg/d1"), ("Musterzahl", "10-20", "U/1"),
    ("Probewert", None, "pg"), ("Testanteil", "30-50", "8."),
]
MORE = [("Zweitwert", "2-8", "ng/ml"), ("Drittwert", "0,5-4,5", "mU/1"), ("Viertwert", "5-9", "f1")]
ORDER = ["Auftrags Nr.", "Anforderungs-Datum", "Anforderungs-Zeit", "Entnahme-Datum", "Entnahme-Zeit"]


def sheet(columns, *, drift=lambda y: 0.0, merged_reference=False):
    """Boxes of a scanned sheet; `drift` moves the results against the names."""
    texts, boxes = [], []

    def box(text, x, y, width):
        texts.append(text)
        boxes.append([x, round(y - 7), x + width, round(y + 7)])

    y = 100.0
    result_x = [700 + 100 * index for index in range(len(columns))]
    lines = []
    for label in ORDER:
        box(label, 230, y, 130)
        lines.append(y)
        y += PITCH
    box("Analyse", 20, y, 64)
    box("Referenzber. Einheit", 205, y, 163)
    lines.append(y)
    y += 2 * PITCH
    analyte_lines = []
    for heading, group in (("Panel A (EDTA)", NAMES), ("Panel B", MORE)):
        box(heading, 20, y, 120)
        y += PITCH
        for name, reference, unit in group:
            if merged_reference and reference:
                box(f"{name} {reference}", 20, y, 250)
            else:
                box(name, 20, y, 100)
                if reference:
                    box(reference, 205, y, 60)
            box(unit, 310, y, 45)
            analyte_lines.append(y)
            y += PITCH
        y += PITCH
    for x, (date, values) in zip(result_x, columns, strict=True):
        for line, text in zip(lines, ["4711", date, "08:00", date, "08:10", "001"], strict=True):
            box(text, x, line + drift(line), 60)
        for line, text in zip(analyte_lines, values, strict=True):
            if text:
                box(text, x + 20, line + drift(line), 35)
    return [{"rec_texts": texts, "rec_scores": [0.99] * len(texts), "rec_boxes": boxes}]


VALUES = ["5.5", "25", "28.4", "39", "1.5 -", "2.25", "7.5"]


def results(source):
    draft = parse_clinical_text(_outcome_from_paddle_results(source).text)
    return draft, [
        (c.normalized["analyte_name"], c.normalized["measured_on"], c.normalized["result_text"])
        for c in draft.candidates
    ]


EXPECTED = [
    ("Beispielwert", "2026-02-03", "5.5"), ("Musterzahl", "2026-02-03", "25"),
    ("Probewert", "2026-02-03", "28.4"), ("Testanteil", "2026-02-03", "39"),
    ("Zweitwert", "2026-02-03", "1.5"), ("Drittwert", "2026-02-03", "2.25"),
    ("Viertwert", "2026-02-03", "7.5"),
]


@pytest.mark.parametrize("drift", [
    lambda y: 0.0,
    # Bent paper: half a row too high at the top, level at the bottom.
    lambda y: -9 + (y - 100) * 0.03,
    lambda y: 8 - (y - 100) * 0.03,
])
@pytest.mark.parametrize("merged_reference", [False, True])
def test_results_stay_with_their_analyte_on_a_bent_page(drift, merged_reference):
    source = sheet([("03.02.26", VALUES)], drift=drift, merged_reference=merged_reference)
    draft, found = results(source)
    assert found == EXPECTED
    assert not draft.warnings
    by_name = {c.normalized["analyte_name"]: c.normalized for c in draft.candidates}
    assert by_name["Beispielwert"]["unit"] == "mg/dl"
    assert by_name["Beispielwert"]["panel"] == "Panel A (EDTA)"
    assert by_name["Zweitwert"]["panel"] == "Panel B"
    assert by_name["Musterzahl"]["abnormal_flag"] == "high"
    assert by_name["Zweitwert"]["abnormal_flag"] == "low"
    assert by_name["Drittwert"]["unit"] == "mU/l"
    assert by_name["Viertwert"]["unit"] == "fl"
    # The percent sign was read as a digit: proposed, never taken over by itself.
    assert by_name["Testanteil"]["unit"] == "%"
    assert not by_name["Testanteil"]["auto_select"]


def test_a_value_that_was_not_read_leaves_its_row_empty_and_asks_for_a_check():
    values = [*VALUES]
    values[1] = ""
    draft, found = results(sheet([("03.02.26", values)], drift=lambda y: -9 + (y - 100) * 0.03))
    assert found == [EXPECTED[0], *EXPECTED[2:]]
    assert draft.warnings
    assert not any(c.selected for c in draft.candidates)


def test_two_dates_with_empty_cells():
    first = ["5.5", "", "28.4", "39", "", "2.25", "7.5"]
    second = ["", "25", "", "40", "1.5", "", "7.7"]
    _, found = results(sheet([("03.02.26", first), ("04.03.26", second)]))
    assert ("Musterzahl", "2026-03-04", "25") in found
    assert ("Beispielwert", "2026-02-03", "5.5") in found
    assert ("Zweitwert", "2026-03-04", "1.5") in found
    assert ("Testanteil", "2026-02-03", "39") in found and ("Testanteil", "2026-03-04", "40") in found
    assert len(found) == 9


def test_a_pairing_that_fits_two_rows_equally_is_refused():
    lines = [100.0, 114.0, 128.0, 142.0]
    assert _only_pairing([93.0, 107.0, 121.0, 135.0], lines, PITCH) == [0, 1, 2, 3]
    assert _only_pairing([107.0, 121.0], lines, PITCH) is None
    # A jump of a whole row inside a column is not paper bending.
    assert _only_pairing([100.0, 107.0], [100.0, 114.0], PITCH) is None


def test_an_uncertain_column_leaves_the_page_as_it_was_read():
    source = sheet([("03.02.26", VALUES)], drift=lambda y: 16 if y > 250 else 0)
    outcome = _outcome_from_paddle_results(source)
    assert "Einheit\t03.02.26" not in outcome.text


def test_block_offsets_point_at_the_text_of_each_cell():
    outcome = _outcome_from_paddle_results(sheet([("03.02.26", VALUES)]))
    cells = [outcome.text[b.start_char : b.end_char] for b in outcome.blocks]
    assert {"Beispielwert", "1,0-9,0", "5.5", "1.5 -"} <= set(cells)
    assert "Probewert\t\tpg\t28.4" in outcome.text


def test_a_misread_umlaut_is_corrected_and_the_read_name_kept():
    source = sheet([("03.02.26", VALUES)])
    texts = source[0]["rec_texts"]
    texts[texts.index("Musterzahl")] = "Mustermăßig"
    draft, _ = results(source)
    normalized = draft.candidates[1].normalized
    assert normalized["analyte_name"] == "Mustermäßig"
    assert normalized["source_analyte_name"] == "Mustermăßig"
