"""Compares what the reader proposes with the truth of the synthetic forms.

    python -m benchmarks.lab_forms.score DIR [--form 7] [--save NAME]

A value counts as right only if its name, number, unit, norm and date all are. What is
wrong and still ticked for taking over is the worst case and stands first.
"""

from __future__ import annotations

import argparse
import json
import re
from collections import Counter
from difflib import SequenceMatcher
from pathlib import Path
from typing import Any

from app.extraction import ExtractionMetadata, OcrBlockMetadata, PageExtractionMetadata
from app.parser import parse_clinical_text
from app.page_words import PageWord, PageWords
from app.table_reader import read_tables
from app.worker import enrich_draft_with_extraction


def letters(text: str) -> str:
    return re.sub(r"[\W_]+", "", text.casefold())


def digits(text: str | None) -> list[float]:
    return [float(number.replace(",", ".")) for number in re.findall(r"\d+(?:[.,]\d+)?", text or "")]


def unit(text: str | None) -> str:
    key = (text or "").casefold().replace("μ", "µ").replace(" ", "").replace(".", "")
    key = re.sub(r"/[i1|]$", "/l", key)
    return re.sub(r"^u(?=[gm])", "µ", key).replace("/ul", "/µl")


def metadata_of(stored: dict[str, Any]) -> ExtractionMetadata:
    pages = [
        PageExtractionMetadata(**{**page, "blocks": tuple(OcrBlockMetadata(**{**block, "bbox": tuple(block["bbox"])}) for block in page["blocks"])})
        for page in stored["pages"]
    ]
    return ExtractionMetadata(**{**stored, "pages": tuple(pages)})


def pages_of(seen: dict[str, Any]) -> list[PageWords]:
    return [
        PageWords(page["page_number"], *(tuple(PageWord(**word) for word in page[key]) for key in ("words", "second")))
        for page in seen["page_words"]
    ]


def proposals(seen: dict[str, Any], reader: str) -> list[dict[str, Any]]:
    if reader == "table":
        found = read_tables(pages_of(seen), seen["text"])
        return [{**candidate.normalized, "ticked": candidate.selected} for candidate in found]
    words = pages_of(seen) if reader == "both" else ()
    draft = enrich_draft_with_extraction(parse_clinical_text(seen["text"], words), metadata_of(seen["metadata"]))
    return [
        {**candidate.normalized, "ticked": candidate.selected}
        for candidate in draft.candidates if candidate.target == "lab_result"
    ]


def compare(rows: list[dict[str, Any]], found: list[dict[str, Any]]) -> list[tuple[str, dict[str, Any] | None, dict[str, Any] | None]]:
    """Pairs every true value with its proposal; the closest pairs first."""
    pairs = []
    for i, row in enumerate(rows):
        for j, item in enumerate(found):
            name, read = letters(row["analyte"]), letters(str(item["analyte_name"]))
            alike = 1.0 if name == read else 0.95 if len(name) > 3 and (name in read or read in name and len(read) > 3) else SequenceMatcher(None, name, read).ratio()
            if alike < 0.75:
                continue
            same_number = item["numeric_result"] == row["number"]
            pairs.append((alike + 0.5 * same_number + 0.3 * (item["measured_on"] == row["date"]), i, j))
    taken_rows: set[int] = set()
    taken_items: set[int] = set()
    result: list[tuple[str, dict[str, Any] | None, dict[str, Any] | None]] = []
    for _, i, j in sorted(pairs, reverse=True):
        if i in taken_rows or j in taken_items:
            continue
        taken_rows.add(i)
        taken_items.add(j)
        row, item = rows[i], found[j]
        problems = [
            problem for problem, wrong in (
                ("number", item["numeric_result"] != row["number"]),
                ("date", item["measured_on"] is not None and item["measured_on"] != row["date"]),
                ("no date", item["measured_on"] is None),
                ("unit", unit(item["unit"]) != unit(row["unit"])),
                ("norm", digits(item["reference_text"]) != digits(row["reference"])),
            ) if wrong
        ]
        if not problems:
            result.append(("right", row, item))
        else:
            grave = {"number", "date", "unit"} & set(problems)
            result.append((("WRONG TICKED: " if item["ticked"] and grave else "incomplete: ") + ", ".join(problems), row, item))
    result += [("lost", row, None) for i, row in enumerate(rows) if i not in taken_rows]
    result += [("EXTRA TICKED" if item["ticked"] else "extra", None, item) for j, item in enumerate(found) if j not in taken_items]
    return result


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("--form", type=int)
    parser.add_argument("--reader", choices=("today", "table", "both"), default="today")
    arguments = parser.parse_args()
    forms = json.loads((arguments.folder / "truth.json").read_text(encoding="utf-8"))
    totals: dict[bool, Counter[str]] = {False: Counter(), True: Counter()}
    kinds: Counter[str] = Counter()
    for form in forms:
        path = (arguments.folder / form["file"]).with_suffix(".seen.json")
        if not path.exists() or (arguments.form and form["number"] != arguments.form):
            continue
        seen = json.loads(path.read_text(encoding="utf-8"))
        if "page_words" not in seen:
            continue
        outcome = compare(form["rows"], proposals(seen, arguments.reader))
        short = Counter(
            "right" if state == "right" else "lost" if state == "lost" else "wrong_ticked" if "TICKED" in state else "extra" if state == "extra" else "incomplete"
            for state, _, _ in outcome
        )
        short["ticked_right"] = sum(state == "right" and bool(item and item["ticked"]) for state, _, item in outcome)
        short["rows"] = len(form["rows"])
        totals[form["held_out"]].update(short)
        if form["held_out"]:
            continue
        kinds.update(state for state, _, _ in outcome if state != "right")
        traits = form["traits"]
        print(f"{form['number']:2d} rows {short['rows']:3d} right {short['right']:3d} lost {short['lost']:3d} incomplete {short['incomplete']:3d} wrong+ticked {short['wrong_ticked']:2d} extra {short['extra']:2d}"
              f"  {traits['language']} {traits['order']} days={traits['days']} unit={traits['unit']} {traits['rules']} skew={traits['skew']} blur={traits['blur']}")
        if arguments.form:
            for state, row, item in outcome:
                if state != "right":
                    shown = item and {key: item[key] for key in ("analyte_name", "result_text", "unit", "reference_text", "measured_on")}
                    print("  ", state, "|", row and (row["analyte"], row["result"], row["unit"], row["reference"], row["date"]), "|", shown)
    for held_out, total in totals.items():
        rows = max(1, total["rows"])
        print(f"{'HELD OUT' if held_out else 'DEVELOPED'}: values {total['rows']}, right {total['right'] / rows:.1%}, ticked right {total['ticked_right'] / rows:.1%}, lost {total['lost'] / rows:.1%}, "
              f"incomplete {total['incomplete'] / rows:.1%}, wrong and ticked {total['wrong_ticked']}, extra {total['extra']}")
    print(kinds.most_common(14))


if __name__ == "__main__":
    main()
