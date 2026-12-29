"""Reads a laboratory table from where its words stand on the page.

No clinic, heading or order of columns is known here. A norm looks like a norm and a
unit like a unit on every form, and what belongs together stands below each other: the
words of a page are put on lines, the gaps they leave open are the borders of the
columns, and what most cells of a column hold tells what the column is. A place that is
not certain is proposed with the reason to look at it, never decided.
"""

from __future__ import annotations

import math
import re
from collections import Counter
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass, field
from statistics import median

from .models import ClinicalCandidate
from .page_words import PageWord, PageWords
from .parser_common import _normalize_german_date
from .parser_lab_tables import _lab_candidate, _laboratory_date, _looks_like_lab_unit, _normalized_lab_unit


@dataclass
class _Atom:
    kind: str  # name, number, norm, unit, mark, date
    text: str
    left: float
    right: float
    # Split off a longer piece of print: its place is reckoned, not seen.
    reckoned: bool = False
    confidence: float | None = None


@dataclass
class _Line:
    middle: float
    height: float
    atoms: list[_Atom] = field(default_factory=list)

    def of(self, *kinds: str) -> list[_Atom]:
        return [atom for atom in self.atoms if atom.kind in kinds]


_NUMBER = r"\d{1,3}(?:[ .]\d{3})+(?:,\d+)?|\d+(?:[.,]\d+)?"
_LIMIT_WORDS = r"bis|ab|unter|über|up to|до|от|менее|более"
_ATOM = re.compile(
    rf"""\s*(?:
      (?P<date>\d{{1,2}}[./]\d{{1,2}}[./](?:\d{{4}}|\d{{2}})(?!\d))
    | (?P<norm>[(\[]?\s*(?:
          (?:{_NUMBER})\s*(?:-|–|—|bis|до)\s*(?:{_NUMBER})
        | (?:{_LIMIT_WORDS})\s+(?:{_NUMBER})
        | (?:<=|>=|=<|=>|≤|≥|<|>)\s*(?:{_NUMBER})
      )\s*[)\]]?)(?![\w/])
    | (?P<power>[(]?[x×*]?\s?10\s?(?:\^|\*|\*\*)?\s?[\d⁰¹²³⁴⁵⁶⁷⁸⁹]{{1,2}}\s?/\s?[A-Za-zА-Яа-яµμ]{{1,3}}[)]?)(?=\s|$)
    | (?P<number>[<>]?\s*(?:{_NUMBER}))(?![\w/^×])
    | (?P<mark>[+\-–*!↑↓▲▼□▢]{{1,3}}|\([+\-]\)|[HL](?!\w))(?=\s|$)
    | (?P<unit>\((?:%|[^\W\d_]{{1,6}}/\s?[^\W\d_]{{1,4}}|fl|pg|sec)\)|%|(?:[^\W\d_]{{0,8}}\.?/\s?[^\W\d_][\w.,²]{{0,8}})|[^\W\d_]{{1,6}}/(?=\s|$)|(?:fl|фл|pg|пг|sec|sek|сек|mm|g|s|ratio|Index|INR)(?![\w/]))(?=\s|[)\]]|$)
    )""",
    re.VERBOSE | re.IGNORECASE,
)
_LETTERS = re.compile(r"[^\W\d_]")
_HIGH = {"+", "++", "+++", "H", "↑", "▲", "(+)"}
_LOW = {"-", "–", "--", "---", "L", "↓", "▼", "(-)"}
_MIN_ROWS = 3
_SLOPES = [step / 1000 for step in range(-30, 31, 2)]


def may_hold_table(words: Sequence[PageWord]) -> bool:
    return len(_body(_lines(words))) >= _MIN_ROWS


@dataclass
class _Heads:
    """The dates above the columns; a sheet names them on its first page only."""

    results: list[_Column]
    dates: dict[int, str]
    width: float

    def of(self, results: list[_Column], width: float) -> dict[int, str] | None:
        if len(results) != len(self.results):
            return None
        # Pages of one document have one size, however far their print reaches.
        same = all(abs(one.left - other.left) < 0.04 * max(self.width, width) for one, other in zip(self.results, results, strict=True))
        return self.dates if same else None


def unseen_numbers(words: Sequence[PageWord], second: Sequence[PageWord]) -> list[tuple[float, float, float, float]]:
    """Where the results stand that the second engine passed over, in its own measure."""
    lines = _lines(words)
    again = _SecondReading(lines, _lines(second))
    again.name_unknown_print()
    body = _body(lines)
    columns = _columns(lines, body) if len(body) >= _MIN_ROWS else None
    if columns is None:
        return []
    places = []
    for line in _within(body, columns):
        for atom, _ in _cells(line, columns).values.values():
            if again.confirms(line, atom) is None and (place := again.place(line, atom)):
                places.append(place)
    return places


def read_tables(pages: Sequence[PageWords], text: str) -> list[ClinicalCandidate]:
    """The laboratory results of a document, page by page."""
    texts = text.split("\f")
    heads: _Heads | None = None
    found: list[ClinicalCandidate] = []
    for page in pages:
        printed = texts[page.page_number - 1] if page.page_number <= len(texts) else ""
        results, heads = _read_page(page, printed, heads)
        found.extend(results)
    sheet_date = _laboratory_date(text)
    days = {candidate.normalized["measured_on"] for candidate in found} - {None}
    if sheet_date is not None and days <= {sheet_date}:
        for candidate in found:
            if candidate.normalized["measured_on"] is None and "laboratory_columns_without_date" not in candidate.normalized["review_reasons"]:
                _date(candidate, sheet_date)
    return found


def _date(candidate: ClinicalCandidate, day: str) -> None:
    reasons = [reason for reason in candidate.normalized["review_reasons"] if reason != "laboratory_date_requires_confirmation"]
    candidate.normalized.update(measured_on=day, review_reasons=reasons, auto_select=not reasons)
    candidate.selected = not reasons


def _read_page(page: PageWords, text: str, heads: _Heads | None) -> tuple[list[ClinicalCandidate], _Heads | None]:
    lines = _lines(page.words)
    again = _SecondReading(lines, _lines(page.second)) if page.second else None
    if again is not None:
        again.name_unknown_print()
        text = f"{text}\n{again.text}"
    body = _body(lines)
    columns = _columns(lines, body) if len(body) >= _MIN_ROWS else None
    if columns is None or len(body := _within(body, columns)) < _MIN_ROWS:
        return [], heads
    width = max(word.right for word in page.words)
    dates = _column_dates(lines, body, columns.results, again)
    if dates:
        heads = _Heads(columns.results, dates, width)
    elif dates is None and heads is not None:
        dates = heads.of(columns.results, width)
    return _rows_to_candidates(lines, body, columns, page=page.page_number, text=text, again=again, dates=dates), heads


def _borrow_dates(rules: list[ClinicalCandidate], table: list[ClinicalCandidate]) -> None:
    """The rules may know the only day of a page from the words around the table."""
    days = {candidate.normalized["measured_on"] for candidate in rules}
    if len(days) == 1 and (day := days.pop()) is not None:
        for candidate in table:
            if candidate.normalized["measured_on"] is None and "laboratory_columns_without_date" not in candidate.normalized["review_reasons"]:
                _date(candidate, day)


def better_reading(known: list[ClinicalCandidate], tables: list[ClinicalCandidate]) -> list[ClinicalCandidate]:
    """One reading per page: the rules for sheets they know, this reader for all others.

    The rules know a sheet when they say of its rows what the table says: name, number
    and norm. The same numbers under other names are a sheet they only guess at.
    """

    def row(candidate: ClinicalCandidate) -> tuple[object, ...]:
        fields = candidate.normalized
        name = re.sub(r"[\W_]+", "", str(fields["analyte_name"]).casefold())
        number = fields["numeric_result"]
        return (name[:12], number if number is not None else str(fields["result_text"]).casefold())

    def bare(candidates: list[ClinicalCandidate]) -> float:
        """The share of rows without a norm or a unit."""
        return sum(not candidate.normalized["reference_text"] or not candidate.normalized["unit"] for candidate in candidates) / max(1, len(candidates))

    result: list[ClinicalCandidate] = []
    for page in sorted({candidate.source.page or 0 for candidate in (*known, *tables)}):
        rules = [candidate for candidate in known if (candidate.source.page or 0) == page]
        table = [candidate for candidate in tables if (candidate.source.page or 0) == page]
        by_rules, by_table = Counter(map(row, rules)), Counter(map(row, table))
        shared = sum((by_rules & by_table).values())
        told, stands = Counter(row(candidate)[1] for candidate in rules), Counter(row(candidate)[1] for candidate in table)
        # Guessing rules take one printed number twice, under two names.
        twice = sum(max(0, told[number] - count) for number, count in stands.items())
        if table and rules:
            _borrow_dates(rules, table)
        if not table or (
            shared >= 0.75 * len(table) and len(rules) >= 0.95 * len(table) and twice <= 0.15 * len(table) and bare(rules) <= bare(table) + 0.1
        ):
            result.extend(rules)
        elif twice > 0.15 * len(table) or len(table) >= 0.6 * len(rules):
            result.extend(table)
        else:
            for candidate in rules:
                if row(candidate) not in by_table:
                    candidate.normalized["review_reasons"] = [*candidate.normalized.get("review_reasons", []), "laboratory_readings_disagree"]
                    candidate.normalized["auto_select"] = False
                    candidate.selected = False
            result.extend(rules)
    return result


# --- Second reading --------------------------------------------------------------------


def _figures(line: _Line) -> list[str]:
    return [figure.replace(",", ".") for atom in line.atoms for figure in re.findall(r"\d+(?:[.,]\d+)?", atom.text)]


class _SecondReading:
    """The same page read by another engine, line for line.

    The two do not measure the sheet alike, so lines are matched by what stands on
    them and by their order, never by exact places.
    """

    def __init__(self, first: list[_Line], second: list[_Line]) -> None:
        self.text = "\n".join(" ".join(atom.text for atom in line.atoms) for line in second)
        self.first = first
        self.pairs: dict[int, _Line] = {}
        # Lines whose name only one engine could spell, and perhaps not rightly.
        self.unsure_names: set[int] = set()
        expected = _alignment(first, second)
        height = max((line.middle for line in second), default=1.0) or 1.0
        choices = []
        for i, line in enumerate(first):
            mine = Counter(_figures(line))
            names = _spelled(line)
            for j, other in enumerate(second):
                away = abs(expected(line.middle) - other.middle) / height
                if away > 0.02:
                    continue
                shared = sum((mine & Counter(_figures(other))).values()) + 1.5 * bool(names and names == _spelled(other))
                if shared:
                    choices.append((shared - 100 * away, i, j))
        self.second = second
        used: set[int] = set()
        for _, i, j in sorted(choices, reverse=True):
            if id(first[i]) not in self.pairs and j not in used:
                self.pairs[id(first[i])] = second[j]
                used.add(j)
        self._across, self._grow = _widths(first, self.pairs)

    def name_unknown_print(self) -> None:
        """Names the first engine saw but could not spell."""
        blanks = [atom for line in self.first for atom in line.of("blank")]
        foreign = len(blanks) > 0.08 * sum(len(line.atoms) for line in self.first)
        for line in self.first:
            other = self.pairs.get(id(line))
            values = line.of("number", "norm", "unit")
            spelled = _leading_name(other) if other is not None and values and (line.of("blank") or foreign) else ""
            if not spelled:
                line.atoms = [atom for atom in line.atoms if atom.kind != "blank"]
                continue
            printed = "".join(atom.text for atom in line.of("name"))
            # A short name in letters only one engine knows is a guess: «ЛПНП» comes as «лини».
            if len(re.findall(r"[а-яё]", spelled, re.IGNORECASE)) < 5 and re.sub(r"\W", "", printed) != re.sub(r"\W", "", spelled):
                self.unsure_names.add(id(line))
            start = min(atom.left for atom in line.atoms)
            end = max([atom.right for atom in line.of("blank") if atom.right <= values[0].left] or [min(atom.left for atom in values) - 1])
            line.atoms = [
                _Atom("name", spelled, start, end),
                *(atom for atom in line.atoms if atom.kind in {"number", "norm", "unit", "mark", "date"} and atom.left >= start),
            ]

    def confirms(self, line: _Line, value: _Atom) -> bool | None:
        """Whether the other engine read this number too; `None`: it saw nothing there."""
        across = self._across
        level = self._level(line)
        if across is None or level is None:
            return None
        height = line.height * self._grow
        left, right = across(value.left) - height, across(value.right) + height
        there = [
            figure
            for other in self.second if abs(other.middle - level) < height * 0.6
            for atom in other.atoms if atom.left < right and atom.right > left
            for figure in re.findall(r"\d+(?:[.,]\d+)?", atom.text)
        ]
        if not there:
            return None
        seen = {figure.replace(",", ".") for figure in there} | {figure for figure in there if figure.isdigit()}
        # A lost decimal sign alone is no other number: the norm of the row tells its size.
        return all(
            figure.replace(",", ".") in seen or re.sub(r"\D", "", figure) in seen
            for figure in re.findall(r"\d+(?:[.,]\d+)?", value.text)
        )

    def place(self, line: _Line, value: _Atom) -> tuple[float, float, float, float] | None:
        level = self._level(line)
        if self._across is None or level is None:
            return None
        half = line.height * self._grow * 0.62
        return (self._across(value.left) - half * 0.8, level - half, self._across(value.right) + half * 0.8, level + half)

    def _level(self, line: _Line) -> float | None:
        """The height of a line in the second reading, between the matched lines around it."""
        other = self.pairs.get(id(line))
        if other is not None:
            return other.middle
        above = [(one.middle, self.pairs[id(one)].middle) for one in self.first if id(one) in self.pairs and one.middle < line.middle]
        below = [(one.middle, self.pairs[id(one)].middle) for one in self.first if id(one) in self.pairs and one.middle > line.middle]
        if not above or not below:
            return None
        (a, x), (b, y) = above[-1], below[0]
        return x + (y - x) * (line.middle - a) / max(1.0, b - a)

    def unit(self, line: _Line) -> str | None:
        other = self.pairs.get(id(line))
        if other is None:
            return None
        units = {_unit_of(atom.text) for atom in other.of("unit")}
        return units.pop() if len(units) == 1 else None


def _alignment(first: list[_Line], second: list[_Line]) -> Callable[[float], float]:
    """Where a line of the first reading stands in the second: both show the same names and numbers."""

    def signs(lines: list[_Line]) -> dict[str, float]:
        places: dict[str, list[float]] = {}
        for line in lines:
            for sign in {_spelled(line), *(figure for figure in _figures(line) if len(figure) > 2)}:
                if len(sign) > 2:
                    places.setdefault(sign, []).append(line.middle)
        return {sign: found[0] for sign, found in places.items() if len(found) == 1}

    one, other = signs(first), signs(second)
    common = sorted((one[sign], other[sign]) for sign in one.keys() & other.keys())
    slopes = [
        (b[1] - a[1]) / (b[0] - a[0])
        for index, a in enumerate(common) for b in common[index + 1 :] if b[0] - a[0] > 5 * first[0].height
    ]
    if len(slopes) >= 3:
        slope = median(slopes)
        start = median(y - slope * x for x, y in common)
        return lambda place: slope * place + start
    tall = max((line.middle for line in first), default=1.0) or 1.0
    height = max((line.middle for line in second), default=1.0) or 1.0
    return lambda place: place / tall * height


def _widths(first: list[_Line], pairs: dict[int, _Line]) -> tuple[Callable[[float], float] | None, float]:
    """How places across the sheet translate, from what both readings show on one line."""
    points = []
    for line in first:
        other = pairs.get(id(line))
        if other is None:
            continue
        for atom in line.atoms:
            same = [piece for piece in other.atoms if piece.text == atom.text and len(atom.text) > 1]
            if len(same) == 1 and sum(piece.text == atom.text for piece in line.atoms) == 1:
                points.append((atom.left, same[0].left))
    points.sort()
    slopes = [
        (b[1] - a[1]) / (b[0] - a[0])
        for index, a in enumerate(points) for b in points[index + 1 :] if b[0] - a[0] > 6 * first[0].height
    ]
    if len(slopes) < 5:
        return None, 1.0
    slope = median(slopes)
    start = median(y - slope * x for x, y in points)
    return (lambda place: slope * place + start), abs(slope)


def _spelled(line: _Line) -> str:
    return re.sub(r"[\W\d_]+", "", "".join(atom.text for atom in line.of("name")).casefold())


def _leading_name(line: _Line) -> str:
    pieces: list[str] = []
    for atom in line.atoms:
        if atom.kind == "name":
            pieces.append(atom.text)
        elif atom.kind == "mark" and not pieces:
            continue
        else:
            break
    name = " ".join(pieces).strip(" .:|")
    return name if len(_LETTERS.findall(name)) >= 2 else ""


# --- Lines -----------------------------------------------------------------------------


def _slope(words: Sequence[PageWord]) -> float:
    """How far the lines of a crooked sheet fall per pixel to the right."""
    heights = [word.bottom - word.top for word in words]
    grain = max(2.0, median(heights) / 4)

    def sharpness(slope: float) -> float:
        bins: Counter[int] = Counter()
        for word in words:
            place = (word.middle - slope * word.left) / grain
            low = math.floor(place)
            bins[low] += 1000 - round(1000 * (place - low))
            bins[low + 1] += round(1000 * (place - low))
        return sum(count * count for count in bins.values())

    return max(_SLOPES, key=lambda slope: (sharpness(slope), -abs(slope)))


def _lines(words: Sequence[PageWord]) -> list[_Line]:
    printed = [word for word in words if word.bottom > word.top]
    if not printed:
        return []
    slope = _slope(printed)
    height = median(word.bottom - word.top for word in printed)
    groups: list[list[tuple[float, PageWord]]] = []
    for level, word in sorted(((word.middle - slope * word.left, word) for word in printed), key=lambda item: item[0]):
        # A line keeps its level: the last words on it say where it is now.
        if groups and level - median(item[0] for item in groups[-1][-4:]) <= height * 0.42:
            groups[-1].append((level, word))
        else:
            groups.append([(level, word)])
    lines = []
    for group in groups:
        line = _Line(median(level for level, _ in group), height)
        for word in _phrases([word for _, word in group], height):
            line.atoms.extend(_atoms(word))
        lines.append(line)
    return _joined_halves(lines, height)


def _phrases(words: list[PageWord], height: float) -> list[PageWord]:
    """Single words with an ordinary blank between them are one piece of print."""
    pieces: list[PageWord] = []
    for word in sorted(words, key=lambda word: word.left):
        last = pieces[-1] if pieces else None
        if last is not None and last.text and word.text and " " not in word.text and word.left - last.right < height * 0.45:
            confidences = [value for value in (last.confidence, word.confidence) if value is not None]
            pieces[-1] = PageWord(
                f"{last.text} {word.text}", last.left, min(last.top, word.top), max(last.right, word.right), max(last.bottom, word.bottom),
                min(confidences) if confidences else None,
            )
        else:
            pieces.append(word)
    return pieces


def _joined_halves(lines: list[_Line], height: float) -> list[_Line]:
    """A bent sheet leaves the name on one line and its values on the next."""
    result: list[_Line] = []
    for line in lines:
        previous = result[-1] if result else None
        if previous is not None and line.middle - previous.middle < height * 0.95:
            halves = sorted((previous, line), key=lambda half: bool(half.of("number", "norm")))
            name, values = halves
            if (
                not name.of("number", "norm", "date") and values.of("number", "norm") and not values.of("date")
                and any(len(_LETTERS.findall(atom.text)) >= 2 for atom in name.of("name"))
                and not any(len(_LETTERS.findall(atom.text)) >= 2 for atom in values.of("name"))
                and max(atom.right for atom in name.of("name")) <= min(atom.left for atom in values.of("number", "norm")) + height
            ):
                previous.atoms = sorted([*previous.atoms, *line.atoms], key=lambda atom: atom.left)
                previous.middle = name.middle
                continue
        result.append(line)
    return result


def _kind(match: re.Match[str]) -> str:
    return "unit" if match.lastgroup == "power" else match.lastgroup or "name"


def _atoms(word: PageWord) -> list[_Atom]:
    """What a piece of print holds; a norm with its unit is two things."""
    text = word.text.replace("μ", "µ").strip()
    if not text:
        return [_Atom("blank", "", word.left, word.right)]
    width = (word.right - word.left) / max(1, len(text))

    def atom(kind: str, start: int, end: int, whole: bool) -> _Atom:
        piece = text[start:end]
        start += len(piece) - len(piece.lstrip())
        end -= len(piece) - len(piece.rstrip())
        return _Atom(kind, text[start:end], word.left + start * width, word.left + end * width, not whole, word.confidence)

    found: list[_Atom] = []
    place = 0
    while place < len(text):
        match = _ATOM.match(text, place)
        if match is None or match.end() == place:
            break
        kind = _kind(match)
        span = match.span(match.lastgroup or 0)
        found.append(atom(kind, *span, span == (0, len(text))))
        place = match.end()
    if place >= len(text) or not text[place:].strip():
        return found
    if found and all(piece.kind == "date" for piece in found):
        # The heads of the columns read in one piece.
        return [*found, atom("name", place, len(text), False)]
    if found and found[0].kind in {"number", "norm"} and len(text[place:].strip()) <= 6 and not re.match(r"\s*[-/.,\d]", text[place:]):
        # A cell with a sign behind it that is no letter of ours: an arrow read as «t».
        rest = text[place:].strip()
        return [*found, atom("unit" if found[-1].kind == "norm" else "mark", place, len(text), False)] if rest else found
    # A name, perhaps with the first cells behind it.
    tail: list[_Atom] = []
    for start in range(1, len(text)):
        if not text[start - 1].isspace() or text[start].isspace():
            continue
        cursor, pieces = start, []
        while cursor < len(text):
            match = _ATOM.match(text, cursor)
            if match is None or match.end() == cursor:
                break
            pieces.append(atom(_kind(match), *match.span(match.lastgroup or 0), False))
            cursor = match.end()
        if cursor >= len(text) and pieces and _LETTERS.search(text[:start]):
            tail = pieces
            return [atom("name", 0, start, False), *tail]
    return [_Atom("name", text, word.left, word.right, False, word.confidence)]


# --- Columns ---------------------------------------------------------------------------


@dataclass
class _Column:
    left: float
    right: float
    kind: str = ""

    def holds(self, atom: _Atom) -> bool:
        return min(self.right, atom.right) - max(self.left, atom.left) > 0.5 * min(self.right - self.left, atom.right - atom.left)


@dataclass
class _Columns:
    name: _Column
    norm: _Column | None
    unit: _Column | None
    results: list[_Column]


def _is_row(line: _Line) -> bool:
    """A name, a number and something that says what the number is."""
    if line.of("date"):
        return False
    values = line.of("number", "norm")
    return bool(values) and (len(values) > 1 or bool(line.of("unit"))) and any(
        len(_LETTERS.findall(atom.text)) >= 2 for atom in line.of("name")
    )


def _body(lines: list[_Line]) -> list[_Line]:
    """From the first to the last printed row; prose with a number stands outside."""
    marked = [index for index, line in enumerate(lines) if _is_row(line) and not any(atom.reckoned for atom in line.of("name"))]
    if len(marked) < _MIN_ROWS:
        marked = [index for index, line in enumerate(lines) if _is_row(line)]
    if len(marked) < _MIN_ROWS:
        return []
    return [line for line in lines[marked[0] : marked[-1] + 1] if line.of("number", "norm") and not line.of("date")]


def _columns(lines: list[_Line], body: list[_Line]) -> _Columns | None:
    norms = _stack(atom for line in body for atom in line.of("norm") if re.search(r"\d\s*\)?\s*[^\d\s<>]+\s*\d", atom.text))
    limits = [atom for line in body for atom in line.of("norm")]
    if norms is None:
        norms = _stack(limits)
    numbers = [atom for line in body for atom in line.of("number")]
    units = [atom for line in body for atom in line.of("unit")]
    printed_units = _stack(units)
    stacks = _stacks(numbers, len(body))
    if norms is not None:
        stacks = [stack for stack in stacks if not _same(stack, norms)]
    if printed_units is not None:
        # «%» is read as a figure now and then: more units than figures, and it is their column.
        stacks = [
            stack for stack in stacks
            if not printed_units.holds(_Atom("", "", stack.left, stack.right))
            or sum(stack.holds(atom) for atom in numbers) > sum(printed_units.holds(atom) for atom in units)
        ]
    if not stacks:
        return None
    unit = _stack(atom for atom in units if not any(stack.holds(atom) for stack in stacks))
    first = min(column.left for column in (*stacks, norms, unit) if column is not None)
    names = [atom for line in body for atom in line.of("name") if len(_LETTERS.findall(atom.text)) >= 2 and atom.left < first]
    if len(names) < _MIN_ROWS:
        return None
    name = _Column(median(atom.left for atom in names), first)
    return _Columns(name, norms, unit, sorted(stacks, key=lambda stack: stack.left))


def _within(body: list[_Line], columns: _Columns) -> list[_Line]:
    """The table begins and ends with rows that fill its columns, not with an address."""

    def fills(line: _Line) -> bool:
        beside = [column for column in (columns.norm, columns.unit) if column is not None]
        kinds = line.of("number", "norm", "unit", "name")
        return any(column.holds(atom) for column in columns.results for atom in line.of("number", "norm")) and (
            not beside or any(column.holds(atom) for column in beside for atom in kinds)
        )

    full = [index for index, line in enumerate(body) if fills(line)]
    return body[full[0] : full[-1] + 1] if full else []


def _stack(atoms: Iterable[_Atom]) -> _Column | None:
    """The place where most of these stand below each other."""
    stacks = _stacks(list(atoms), 0)
    return max(stacks, key=lambda stack: stack.right - stack.left) if len(stacks) == 1 else (stacks[0] if stacks else None)


def _stacks(atoms: list[_Atom], rows: int) -> list[_Column]:
    groups: list[list[_Atom]] = []
    for atom in sorted(atoms, key=lambda atom: atom.left + atom.right):
        for group in groups:
            left, right = median(item.left for item in group), median(item.right for item in group)
            if min(right, atom.right) - max(left, atom.left) > 0.25 * min(right - left, atom.right - atom.left):
                group.append(atom)
                break
        else:
            groups.append([atom])
    needed = max(2, round(rows * 0.12))
    kept = [group for group in groups if len(group) >= needed] or ([max(groups, key=len)] if groups else [])
    kept.sort(key=len, reverse=True)
    return [_Column(median(item.left for item in group), median(item.right for item in group)) for group in kept]


def _same(one: _Column, other: _Column) -> bool:
    return min(one.right, other.right) - max(one.left, other.left) > 0.5 * min(one.right - one.left, other.right - other.left)


# --- Rows ------------------------------------------------------------------------------


def _nearest(columns: list[_Column], atom: _Atom) -> _Column:
    return min(columns, key=lambda column: min(abs(column.left - atom.left), abs(column.right - atom.right), abs((column.left + column.right) - (atom.left + atom.right)) / 2))


def _column_dates(
    lines: list[_Line], body: list[_Line], results: list[_Column], again: _SecondReading | None = None
) -> dict[int, str] | None:
    """The dates above the results; `None`: the page heads no column with a date."""
    above = [line for line in lines if line.middle < body[0].middle and len(line.of("date")) >= (2 if len(results) > 1 else 1)]
    for line in reversed(above):
        dates = line.of("date")
        if len(results) == 1:
            # Right above the only column of results, among the heads of the others.
            column = results[0]
            if body[0].middle - line.middle > 4.5 * line.height:
                break
            dates = [atom for atom in dates if atom.left - line.height <= (column.left + column.right) / 2 <= atom.right + line.height]
            if len(dates) != 1:
                continue
        placed: dict[int, str] = {}
        other = again.pairs.get(id(line)) if again is not None else None
        # Two samples of one day are rare; both engines have to see them.
        sure = other is not None and [atom.text for atom in other.of("date")] == [atom.text for atom in dates]
        if len(dates) == len(results) and all(atom.reckoned for atom in dates):
            # Read in one piece, their order is sure and their places are not.
            ordered = [_normalize_german_date(atom.text) for atom in dates]
            return {} if None in ordered or (len(set(ordered)) < len(ordered) and not sure) else {index: str(iso) for index, iso in enumerate(ordered)}
        for atom in dates:
            index = results.index(_nearest(results, atom))
            iso = _normalize_german_date(atom.text)
            if index in placed or iso is None or (iso in placed.values() and not sure):
                return {}
            placed[index] = iso
        return placed
    return None


def _rows_to_candidates(
    lines: list[_Line], body: list[_Line], columns: _Columns, *, page: int, text: str, again: _SecondReading | None, dates: dict[int, str] | None
) -> list[ClinicalCandidate]:
    sheet_date = _laboratory_date(text)
    rows = {id(line) for line in body}
    first, last = body[0].middle, body[-1].middle
    panel = ""
    found: list[ClinicalCandidate] = []
    for line in lines:
        if line.middle > last:
            break
        name = _name_of(line, columns)
        if id(line) not in rows:
            if name and not name.startswith("(") and not line.of("date") and (line.middle >= first or first - line.middle < 3 * line.height):
                panel = name if name[:1].isupper() or not found else panel
            continue
        if not name:
            continue
        cells = _cells(line, columns)
        for index, (atom, attached) in cells.values.items():
            reasons: list[str] = []
            if index in cells.doubtful:
                reasons.append("laboratory_number_format_requires_confirmation")
            measured_on = sheet_date if dates is None else dates.get(index)
            if dates is None and len(columns.results) > 1:
                measured_on = None
                reasons.append("laboratory_columns_without_date")
            unit = _unit_of(attached or cells.unit)
            if again is not None:
                if id(line) in again.unsure_names:
                    reasons.append("laboratory_name_requires_confirmation")
                if again.confirms(line, atom) is False:
                    reasons.append("laboratory_number_requires_confirmation")
                if (unit is None or not _known_unit(unit)) and (other := again.unit(line)):
                    unit = other
            if (columns.unit is not None or attached or cells.unit) and (unit is None or not _known_unit(unit)):
                reasons.append("laboratory_unit_requires_confirmation")
            candidate = _lab_candidate(
                analyte=name, result_text=re.sub(r"\s+", "", atom.text) if re.match(r"\s*[<>]", atom.text) else atom.text,
                unit=unit, reference_text=_norm_text(cells.norm), measured_on=measured_on, panel=panel or "Labor", page_number=page,
                source_text="\t".join(piece.text for piece in line.atoms), review_reasons=tuple(reasons),
            )
            _check(candidate, cells.marks.get(index))
            found.append(candidate)
    return found


def _name_of(line: _Line, columns: _Columns) -> str:
    border = columns.name.right
    others = [column for column in (columns.norm, columns.unit, *columns.results) if column is not None]
    pieces = [
        atom for atom in line.atoms
        if atom.left < border - 1 and not any(column.holds(atom) and (atom.kind != "name" or atom.left > column.left - line.height / 2) for column in others)
    ]
    # A pen mark or a flag may stand in front of the name.
    pieces = [atom for atom in pieces if _LETTERS.search(atom.text) or re.search(r"\d", atom.text) or atom.kind == "mark"]
    while pieces and (pieces[0].kind == "mark" or len(pieces[0].text) == 1) and len(pieces) > 1:
        pieces.pop(0)
    while pieces and pieces[-1].kind == "mark":
        pieces.pop()
    name = " ".join(atom.text for atom in pieces if atom.kind != "date").strip(" .:|<>«»~*_—-")
    return name if len(_LETTERS.findall(name)) >= 2 else ""


@dataclass
class _Cells:
    norm: str | None = None
    unit: str | None = None
    values: dict[int, tuple[_Atom, str | None]] = field(default_factory=dict)
    marks: dict[int, str] = field(default_factory=dict)
    # Results whose cell holds more than one number.
    doubtful: set[int] = field(default_factory=set)


def _cells(line: _Line, columns: _Columns) -> _Cells:
    cells = _Cells()
    border = columns.name.right
    norms: list[str] = []
    atoms = [atom for atom in line.atoms if atom.right > border - 1 or atom.kind in {"norm", "mark"}]
    last: int | None = None
    for position, atom in enumerate(atoms):
        in_unit = columns.unit is not None and columns.unit.holds(atom)
        in_norm = columns.norm is not None and columns.norm.holds(atom)
        in_results = any(column.holds(atom) for column in columns.results)
        if in_unit and not in_results and atom.kind != "norm":
            if atom.kind != "mark" or atom.text in {"%", "*"}:
                cells.unit = cells.unit or atom.text
        elif atom.kind == "norm":
            if not in_norm and in_results and re.match(r"\s*[<>]", atom.text):
                last = columns.results.index(_nearest(columns.results, atom))
                cells.values[last] = (atom, None)
            else:
                norms.append(atom.text)
        elif in_norm and not in_results and atom.kind in {"number", "name"} and re.search(r"\d", atom.text):
            norms.append(atom.text)
        elif atom.kind == "number":
            index = columns.results.index(_nearest(columns.results, atom))
            if index in cells.values:
                cells.doubtful.add(index)
            else:
                cells.values[index] = (atom, None)
            last = index
        elif atom.kind == "unit":
            previous = atoms[position - 1] if position else None
            if previous is not None and previous.kind == "number" and last is not None and cells.values.get(last, (None, None))[0] is previous:
                cells.values[last] = (previous, atom.text)
            else:
                cells.unit = cells.unit or atom.text
        elif atom.kind == "mark":
            cells.marks.setdefault(last if last is not None else 0, atom.text)
    cells.norm = _repaired_norm(norms)
    return cells


def _repaired_norm(pieces: list[str]) -> str | None:
    """A norm in pieces, or one whose dash was lost: «27, 033, 0» and «2,152,55»."""
    if not pieces:
        return None
    text = " ".join(pieces)
    whole = re.sub(r"\s*([.,])\s*(?=\d)", r"\1", text).strip("()[] ")
    match = _ATOM.fullmatch(whole)
    if match is not None and match.lastgroup == "norm":
        return whole
    if re.search(r"[^\d.,\s]", whole):
        return text
    # Both limits carry the same decimals, and the first is the lower one.
    for decimals in (1, 2, 3):
        split = re.fullmatch(rf"(\d+[.,]\d{{{decimals}}})\s*(\d+[.,]\d{{{decimals}}})", whole)
        if split and float(split[1].replace(",", ".")) < float(split[2].replace(",", ".")):
            return f"{split[1]} - {split[2]}"
    split = re.fullmatch(r"(\d+)\s+(\d+)", whole)
    if split and int(split[1]) < int(split[2]):
        return f"{split[1]} - {split[2]}"
    return text


def _unit_of(text: str | None) -> str | None:
    if not text:
        return None
    raw = text.strip().strip("()[] ")
    # A norm and its unit in one cell: «0.25 - 5 (uUl/ml».
    if match := re.fullmatch(r"[\d.,\s<>=-]+\(?\s*([A-Za-zµ%][^\s()]*)", raw):
        raw = match[1]
    raw = re.sub(r"^[uµ]U[l1I]?/", "µU/", raw)
    # The small l of the litre is the letter scans lose first.
    if re.fullmatch(r"[A-Za-zµμ]{1,5}/", raw):
        raw += "l"
    raw = re.sub(r"(?<=/)(?:[I1|])$", "l", raw)
    raw = re.sub(r"(?<=/)di$", "dl", raw)
    raw = re.sub(r"(?<=/)m[i1I]$", "ml", re.sub(r"(?<=/)d[1I]$", "dl", raw))
    # There are no thousands in a picolitre: the micro sign lost its tail.
    raw = re.sub(r"^(Tsd\.?|Mio\.?)/[pu]l$", r"\1/µl", raw)
    raw = {"UA": "U/l", "f": "fl", "f1": "fl", "fI": "fl", "$": "%", "§": "%", "&": "%", "°/o": "%", "o/o": "%"}.get(raw, raw)
    return _normalized_lab_unit(raw) or raw


def _known_unit(unit: str) -> bool:
    return _looks_like_lab_unit(unit) or bool(
        re.fullmatch(r"[x×*]?\s?10\s?[\^*]*\s?[\d⁰¹²³⁴⁵⁶⁷⁸⁹]{1,2}\s?/\s?(?:[lLл]|[uµ]l|мкл)", unit)
        or re.fullmatch(r"(?:м?к?г|мг|нг|пг|м?к?моль|ммоль|нмоль|пмоль|м?к?М?Ед|мМЕ|МЕ|мкМЕ|тыс\.?|млн\.?)/(?:л|мл|дл|мкл)|мм/ч(?:ас)?|фл|пг|сек|мл/мин(?:/1[.,]73\s?м[2²])?", unit, re.IGNORECASE)
        or re.fullmatch(r"mL?/min/1[.,]73\s?m[2²]|mm/h|ratio|INR|Index", unit, re.IGNORECASE)
    )


def _norm_text(text: str | None) -> str | None:
    if text is None:
        return None
    text = text.strip().strip("()[] ")
    return re.sub(r"=<", "<=", re.sub(r"=>", ">=", text)).replace("≤", "<=").replace("≥", ">=")


def _check(candidate: ClinicalCandidate, mark: str | None) -> None:
    """The sheet itself says when a number was misread: by its mark and by its norm."""
    values = candidate.normalized
    number, low, high = values["numeric_result"], values["reference_low"], values["reference_high"]
    reasons: list[str] = []
    if mark in _HIGH | _LOW and number is not None and (low is not None or high is not None):
        above, below = high is not None and number >= high, low is not None and number <= low
        if (mark in _HIGH and not above) or (mark in _LOW and not below):
            reasons.append("laboratory_mark_contradicts_reference")
    if number and (limit := high or low) and not limit / 40 <= number <= limit * 40:
        reasons.append("laboratory_number_far_from_reference")
    if reasons:
        values["review_reasons"] = [*values["review_reasons"], *reasons]
        values["auto_select"] = False
        candidate.selected = False
