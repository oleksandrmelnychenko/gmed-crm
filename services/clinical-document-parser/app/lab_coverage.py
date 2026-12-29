"""Laboratory rows that stand in the text but did not become a proposal.

Tables are read by layout rules, and a sheet that fits none of them used to lose
its rows without a word. This check knows nothing about the layout: a printed row
is a name, a reference and a result. What is missing is named to the reviewer.
"""

from __future__ import annotations

import re

from .models import ClinicalCandidate

_NUMBER = r"\d+(?:[.,]\d+)?"
_REFERENCE = re.compile(rf"(?<![\w.,-])(?:{_NUMBER}\s*(?:-|–|—|bis)\s*{_NUMBER}|(?:<=|>=|≤|≥|<|>)\s*{_NUMBER})(?![\w-])")
# «*1» points to a footnote, not to a result.
_RESULT = re.compile(rf"(?<![\w.,/*-])(?:<|>)?{_NUMBER}(?![\w.,/-])")
_DATE = re.compile(r"\d{1,2}\.\d{1,2}\.(?:\d{4}|\d{2})(?!\d)")
_NAME = re.compile(r"^[\W\d_]*([^\W\d_][^\t]{1,70}?)\s*$")
# Fewer rows than this on a page are prose with numbers, not a table.
_MIN_TABLE_ROWS = 3
_MAX_LINE = 140
_MAX_NAMED_ROWS = 12


def _key(value: str) -> str:
    return re.sub(r"[\W_]+", "", value.casefold())


def _row_name(line: str) -> str | None:
    if len(line) > _MAX_LINE or _DATE.search(line):
        return None
    without_notes = re.sub(r"\([^()]*\)", " ", line)
    reference = _REFERENCE.search(without_notes)
    if reference is None:
        return None
    before, after = without_notes[: reference.start()], without_notes[reference.end() :]
    # The result stands behind the reference or between the name and the reference.
    result = _RESULT.search(before) or _RESULT.search(after)
    if result is None:
        return None
    name = before[: result.start()] if result.string is before else before
    match = _NAME.match(name.strip(" \t:|"))
    if match is None or len(re.findall(r"[^\W\d_]", match.group(1))) < 2 or len(match.group(1).split()) > 7:
        return None
    return match.group(1).strip()


def unread_laboratory_rows(text: str, candidates: list[ClinicalCandidate]) -> dict[int, list[str]]:
    """The printed rows without a proposal, by page."""
    missing: dict[int, list[str]] = {}
    for number, page in enumerate(text.split("\f"), start=1):
        rows = [
            (line, name)
            for line in (re.sub(r"[ ]{2,}|\t+", "\t", raw).strip() for raw in page.splitlines())
            if (name := _row_name(line)) is not None
        ]
        if len(rows) < _MIN_TABLE_ROWS:
            continue
        read = [
            (
                _key(str(candidate.normalized.get("analyte_name") or "")),
                _digits(str(candidate.normalized.get("result_text") or "")),
                _digits(str(candidate.normalized.get("reference_text") or "")),
            )
            for candidate in candidates
            if candidate.target == "lab_result" and candidate.source.page in {None, number}
        ]
        lost = [
            line.replace("\t", "  ")
            for line, name in rows
            if not any(
                result in _digits(line)
                # A misread name may have been corrected; its reference still tells the row.
                and (analyte in _key(line) or _key(name) in analyte or (reference and reference in _digits(line)))
                for analyte, result, reference in read
            )
        ]
        if lost:
            missing[number] = lost
    return missing


def _digits(value: str) -> str:
    return re.sub(r"[^\d]+", " ", value).strip()


def coverage_warnings(text: str, candidates: list[ClinicalCandidate]) -> list[str]:
    return [
        f"Laboratory rows on page {page} were not taken over ({len(rows)}): " + " | ".join(rows[:_MAX_NAMED_ROWS])
        for page, rows in unread_laboratory_rows(text, candidates).items()
    ]
