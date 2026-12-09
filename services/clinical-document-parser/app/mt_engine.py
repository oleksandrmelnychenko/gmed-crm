"""Offline machine-translation drafts for de/ru/uk/en/es clinical text.

The output is a draft for human review, never a verified translation. PDF line
wraps are reflowed into paragraphs first. Names, addresses and other
``protected`` terms (plus names after titles, streets and postcodes found
automatically), every digit-bearing token, glossary terms and characters the
model vocabulary cannot encode are replaced with ``XQn`` placeholders before
inference (the OPUS-MT models copy that shape verbatim, while they rewrite
years and drop dates). A segment whose placeholders do not come back exactly
once is retried with a wider beam, then with numbers visible, then with only
names/symbols masked, and finally fully unmasked; the fallbacks copy source
number spellings back in order and count as a warning. Output never contains
the SentencePiece unknown marker "⁇" or a translated protected name: such a
segment keeps its source text.

Everything except :class:`CTranslate2Backend` is pure and unit-testable with a
fake backend. Never log source or translated text: it is medical data.
"""
from __future__ import annotations

import json
import logging
import os
import re
import textwrap
import threading
import time
from collections import Counter, OrderedDict
from dataclasses import dataclass, field
from pathlib import Path
from typing import Protocol

from .mt_models import MODELS  # noqa: F401 - re-exported registry of pinned models

LANGUAGES = ("de", "ru", "uk", "en", "es")
MAX_SOURCE_CHARS = 100_000
MAX_OUTPUT_CHARS = int(os.environ.get("MT_MAX_OUTPUT_CHARS", "300000"))
MAX_SEGMENTS = int(os.environ.get("MT_MAX_SEGMENTS", "1500"))
MAX_AUTO_PROTECTED = 300
MAX_PROTECTED_TERMS = 400
DEFAULT_BEAM = 4
RETRY_BEAM = 8
MAX_SEGMENT_CHARS = 400

_ZLE_TAG = {"ru": ">>rus<<", "uk": ">>ukr<<"}
_MODEL_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*")
_CONTROL_CHARS = re.compile(r"[\x00-\x08\x0b\x0e-\x1f\x7f]")

_log = logging.getLogger(__name__)


@dataclass(frozen=True)
class Hop:
    model: str
    tag: str | None = None


def route(source: str, target: str) -> list[Hop]:
    """Model hops for a language pair; ru<->uk and zle<->es pivot through English."""
    if source not in LANGUAGES or target not in LANGUAGES:
        raise UnsupportedLanguage(source if source not in LANGUAGES else target)
    if source == target:
        raise SameLanguage(source)
    zle = {"ru", "uk"}
    if source in zle and target in zle:
        return [Hop("zle-en"), Hop("en-zle", _ZLE_TAG[target])]
    if source in zle and target == "es":
        return [Hop("zle-en"), Hop("en-es")]
    if source == "es" and target in zle:
        return [Hop("es-en"), Hop("en-zle", _ZLE_TAG[target])]
    if source in zle:
        return [Hop(f"zle-{target}")]
    if target in zle:
        return [Hop(f"{source}-zle", _ZLE_TAG[target])]
    return [Hop(f"{source}-{target}")]


def parse_model_routes(spec: str | None) -> dict[tuple[str, str], str]:
    """``MT_MODEL_ROUTES``: comma-separated ``src>tgt:model`` overrides.

    Example: ``de>uk:de-zle-opus_ft_clean_0_3,uk>de:zle-de-opus_ft_clean_0_3``.
    Only direct (single-hop) pairs can be overridden; the model name is a
    directory name (no paths). Invalid entries are skipped with a warning, so a
    typo never breaks translation: the pair keeps its baseline model.
    """
    routes: dict[tuple[str, str], str] = {}
    for entry in (spec or "").split(","):
        entry = entry.strip()
        if not entry:
            continue
        pair, _, model = entry.partition(":")
        source, _, target = pair.strip().partition(">")
        source, target, model = source.strip(), target.strip(), model.strip()
        if (source not in LANGUAGES or target not in LANGUAGES or source == target
                or len(route(source, target)) != 1 or not _MODEL_NAME.fullmatch(model)):
            _log.warning("MT_MODEL_ROUTES: ignoring invalid entry %r", entry)
            continue
        routes[(source, target)] = model
    return routes


class TranslationError(Exception):
    code = "translation_failed"


class UnsupportedLanguage(TranslationError):
    code = "unsupported_language"


class SameLanguage(TranslationError):
    code = "same_language"


class EmptyText(TranslationError):
    code = "empty_text"


class TooLarge(TranslationError):
    code = "too_large"


class ModelUnavailable(TranslationError):
    code = "model_unavailable"


class TranslationTimeout(TranslationError):
    code = "translation_timeout"


def _check_deadline(deadline: float | None) -> None:
    if deadline is not None and time.monotonic() > deadline:
        raise TranslationTimeout()


class Backend(Protocol):
    """Translates already segmented (and masked) sentences with one model."""

    def available(self, model: str) -> bool: ...

    def translate(self, model: str, texts: list[str], tag: str | None, beam_size: int) -> list[str]: ...


# --------------------------------------------------------------------------
# Language detection
# --------------------------------------------------------------------------

_CYRILLIC = re.compile("[\u0400-\u04FF]")
_LATIN = re.compile(r"[A-Za-zÄÖÜäöüß]")
_UKRAINIAN = re.compile(r"[іїєґІЇЄҐ]")
_DE_STOP = frozenset((
    "der die das und ist nicht mit von den dem des ein eine einer eines im zu zur zum auf für bei wir "
    "sich auch nach sowie wurde wird werden am ab seit über unter oder als kein keine vom beim frau herr "
    "patientin patienten bitte"
).split())
# Words shared with German (in, an, am, so, ...) and single letters are omitted.
_EN_STOP = frozenset((
    "the and is of with to for on was were not by at this that from he she his her has have "
    "been be are there which after without due"
).split())
_GERMAN_LETTERS = re.compile(r"[äöüßÄÖÜ]")
_ES_STOP = frozenset((
    "el la los las un una unos unas de del al en con por para que es son fue fueron "
    "como pero sin sobre entre paciente clínica diagnóstico tratamiento antecedentes"
).split())
_SPANISH_LETTERS = re.compile(r"[áéíóúñ¿¡ÁÉÍÓÚÑ]")


def detect_language(text: str) -> str:
    cyrillic = len(_CYRILLIC.findall(text))
    latin = len(_LATIN.findall(text))
    if cyrillic > latin:
        return "uk" if _UKRAINIAN.search(text) else "ru"
    words = re.findall(r"[a-zäöüßáéíóúñ]+", text.casefold())
    de = sum(word in _DE_STOP for word in words) + 2 * len(_GERMAN_LETTERS.findall(text))
    en = sum(word in _EN_STOP for word in words)
    es = sum(word in _ES_STOP for word in words) + 2 * len(_SPANISH_LETTERS.findall(text))
    if es > de and es > en:
        return "es"
    return "en" if en > de else "de"


# --------------------------------------------------------------------------
# Glossary
# --------------------------------------------------------------------------

@dataclass(frozen=True)
class Repair:
    pattern: re.Pattern[str]
    replacement: str
    source: re.Pattern[str] | None


@dataclass(frozen=True)
class SourceRule:
    """A source-text expansion (abbreviation or rewrite) applied before inference."""

    pattern: re.Pattern[str]
    replacement: str
    source_language: str = "de"
    target_language: str | None = None


@dataclass(frozen=True)
class Term:
    """A source term replaced by a fixed, reviewed target rendering.

    The term is masked like a name, so the model cannot drop or garble it; the
    rendering is inserted in its base form (grammatical case is not adapted).
    """

    pattern: re.Pattern[str]
    renderings: dict[str, str]
    source_language: str = "de"
    literal: bool = False
    is_override: bool = False


def _literal_boundary_pattern(source_text: str, *, case_sensitive: bool) -> re.Pattern[str]:
    """Compile a safe literal pattern with word boundaries; never treats user text as regex."""
    escaped = re.escape(source_text)
    prefix = r"(?<![\w.])" if source_text[0].isalnum() else ""
    suffix = r"(?!\w)" if source_text[-1].isalnum() else ""
    flags = 0 if case_sensitive else re.IGNORECASE
    return re.compile(prefix + escaped + suffix, flags)


def _extract_override_entry(entry: object) -> tuple[str, str, str | None, str, str, bool] | None:
    if isinstance(entry, dict):
        get = entry.get
    else:
        get = lambda key, default=None: getattr(entry, key, default)  # noqa: E731
    kind = str(get("entry_kind") or "").strip().lower()
    if kind not in ("term", "abbreviation", "heading", "rewrite"):
        return None
    src_lang = str(get("source_language") or "de").strip().lower()
    if src_lang not in LANGUAGES:
        return None
    raw_tgt = get("target_language")
    tgt_lang = str(raw_tgt).strip().lower() if raw_tgt is not None and str(raw_tgt).strip() else None
    if tgt_lang is not None and tgt_lang not in LANGUAGES:
        return None
    if kind in ("term", "heading") and (tgt_lang is None or tgt_lang == src_lang):
        return None
    source_text = _CONTROL_CHARS.sub("", str(get("source_text") or "")).strip()
    target_text = _CONTROL_CHARS.sub("", str(get("target_text") or "")).strip()
    if not source_text or not target_text or len(source_text) > 256 or len(target_text) > 512:
        return None
    case_sensitive = bool(get("case_sensitive", False))
    return (kind, src_lang, tgt_lang, source_text, target_text, case_sensitive)


@dataclass(frozen=True)
class Glossary:
    abbreviations: tuple[SourceRule | tuple[re.Pattern[str], str], ...] = ()
    terms: tuple[Term, ...] = ()
    repairs: dict[str, tuple[Repair, ...]] = field(default_factory=dict)
    headings: tuple[Term, ...] = ()
    titles: dict[str, dict[str, str]] = field(default_factory=dict)

    @classmethod
    def load(cls, path: Path) -> "Glossary":
        data = json.loads(path.read_text(encoding="utf-8"))
        abbreviations = tuple(
            SourceRule(
                re.compile(r"(?<![\w.])(?:" + item["pattern"] + r")(?!\w)"),
                item["replacement"],
                source_language="de",
                target_language=None,
            )
            for item in data.get("de_abbreviations", []) + data.get("de_rewrites", [])
        )
        terms = tuple(
            Term(
                re.compile(r"(?<![\w.])(?:" + item["pattern"] + r")(?!\w)"),
                {language: value for language, value in item.items() if language in LANGUAGES},
                source_language="de",
                literal=False,
                is_override=False,
            )
            for item in data.get("de_terms", [])
        )
        repairs = {
            language: tuple(
                Repair(
                    re.compile(r"(?<!\w)(?:" + item["pattern"] + r")(?!\w)", re.IGNORECASE),
                    item["replacement"],
                    re.compile(item["source"], re.IGNORECASE) if item.get("source") else None,
                )
                for item in items
            )
            for language, items in data.get("repairs", {}).items()
        }
        headings = tuple(
            Term(
                re.compile(r"(?:" + item["pattern"] + r")\s*(?P<colon>:?)", re.IGNORECASE),
                {language: value for language, value in item.items() if language in LANGUAGES},
                source_language="de",
                literal=False,
                is_override=False,
            )
            for item in data.get("de_headings", [])
        )
        titles = {title: dict(renderings) for title, renderings in data.get("de_titles", {}).items()}
        return cls(abbreviations, terms, repairs, headings, titles)

    def with_overrides(self, entries: list[object] | tuple[object, ...] | None) -> "Glossary":
        """Return a new Glossary with dynamic DB overrides taking precedence over static rules.

        All user-supplied ``source_text`` strings are compiled with ``re.escape`` (strict
        literal matching) and inserted literally, preventing regex injection or ReDoS.
        """
        if not entries:
            return self
        normalized = [
            parsed
            for raw in entries
            if (parsed := _extract_override_entry(raw)) is not None
        ]
        if not normalized:
            return self
        # Longest source phrases win over shorter substrings.
        normalized.sort(key=lambda item: (-len(item[3]), item[3]))
        extra_abbreviations: list[SourceRule] = []
        extra_terms: list[Term] = []
        extra_headings: list[Term] = []
        for kind, src_lang, tgt_lang, source_text, target_text, case_sensitive in normalized:
            if kind in ("abbreviation", "rewrite"):
                extra_abbreviations.append(
                    SourceRule(
                        _literal_boundary_pattern(source_text, case_sensitive=case_sensitive),
                        target_text,
                        source_language=src_lang,
                        target_language=tgt_lang,
                    )
                )
            elif kind == "term" and tgt_lang is not None:
                extra_terms.append(
                    Term(
                        _literal_boundary_pattern(source_text, case_sensitive=case_sensitive),
                        {tgt_lang: target_text},
                        source_language=src_lang,
                        literal=True,
                        is_override=True,
                    )
                )
            elif kind == "heading" and tgt_lang is not None:
                flags = 0 if case_sensitive else re.IGNORECASE
                extra_headings.append(
                    Term(
                        re.compile(re.escape(source_text) + r"\s*(?P<colon>:?)", flags),
                        {tgt_lang: target_text},
                        source_language=src_lang,
                        literal=True,
                        is_override=True,
                    )
                )
        if not (extra_abbreviations or extra_terms or extra_headings):
            return self
        return Glossary(
            abbreviations=tuple(extra_abbreviations) + self.abbreviations,
            terms=tuple(extra_terms) + self.terms,
            repairs=self.repairs,
            headings=tuple(extra_headings) + self.headings,
            titles=self.titles,
        )

    def title_span(self, text: str, protected: list[str], source_language: str,
                   target_language: str) -> list[tuple[int, int, str]]:
        """Sentence-initial ``Frau Muster`` -> ``Г-жа Muster``.

        At the start of a sentence the models tend to read "Frau" as the
        subject ("Жінка представила Muster ..."); mid-sentence they handle it
        and repairs fix the rendering, so only the sentence start is masked.
        """
        match = re.match(r"(Frau|Herrn?) ", text)
        if source_language != "de" or not match:
            return []
        rendering = self.titles.get(match.group(1), {}).get(target_language)
        for start, end in protected_spans(text, protected):
            if start == match.end() and rendering:
                return [(0, end, f"{rendering} {text[start:end]}")]
        return []

    def is_heading(self, line: str, source_language: str) -> bool:
        stripped = line.strip()
        return any(
            heading.source_language == source_language and heading.pattern.fullmatch(stripped)
            for heading in self.headings
        )

    def heading(self, line: str, source_language: str, target_language: str) -> str | None:
        """Reviewed rendering of a whole-line section heading (keeps a trailing colon)."""
        stripped = line.strip()
        for heading in self.headings:
            if heading.source_language != source_language:
                continue
            match = heading.pattern.fullmatch(stripped)
            rendering = heading.renderings.get(target_language)
            if match and rendering:
                return rendering + match.group("colon")
        return None

    def expand(self, text: str, source_language: str, target_language: str | None = None) -> str:
        """Expand source abbreviations/rewrites; a final abbreviation keeps its sentence period."""
        for rule in self.abbreviations:
            if isinstance(rule, SourceRule):
                if rule.source_language != source_language:
                    continue
                if (
                    rule.target_language is not None
                    and rule.target_language != target_language
                ):
                    continue
                pattern, replacement = rule.pattern, rule.replacement
            else:
                if source_language != "de":
                    continue
                pattern, replacement = rule
            text = pattern.sub(
                lambda match, r=replacement: r + ("." if _ends_sentence(match) else ""), text,
            )
        return text

    def term_spans(
        self,
        text: str,
        source_language: str,
        target_language: str,
        *,
        overrides_only: bool = False,
    ) -> list[tuple[int, int, str]]:
        spans: list[tuple[int, int, str]] = []
        for term in self.terms:
            if term.source_language != source_language:
                continue
            if overrides_only and not term.is_override:
                continue
            rendering = term.renderings.get(target_language)
            if not rendering:
                continue
            for match in term.pattern.finditer(text):
                end = match.end() - 1 if _ends_sentence(match) else match.end()
                if term.literal or "\\" not in rendering:
                    rendered = rendering
                else:
                    # Static mt_glossary.json renderings may reuse captured groups, e.g. "Grad (\d)" -> "\1 степени".
                    rendered = match.expand(rendering)
                spans.append((match.start(), end, rendered))
        return spans

    def repair(self, source: str, translated: str, target_language: str) -> str:
        for repair in self.repairs.get(target_language, ()):
            if repair.source is not None and not repair.source.search(source):
                continue
            translated = repair.pattern.sub(
                lambda match, r=repair: _keep_initial_case(
                    match.group(), match.expand(r.replacement) if "\\" in r.replacement else r.replacement),
                translated,
            )
        return translated


def _match_initial_case(source: str, translated: str) -> str:
    """Capitalize a translation whose sentence starts with a lowercase glossary rendering."""
    first_source = _LETTER_AT_START.search(source)
    first_target = _LETTER_AT_START.search(translated)
    if first_source and first_target and first_source.group(1).isupper() and first_target.group(1).islower():
        index = first_target.start(1)
        return translated[:index] + translated[index].upper() + translated[index + 1:]
    return translated


_LETTER_AT_START = re.compile(r"^[^\w]*([^\W\d_])")


def _ends_sentence(match: re.Match[str]) -> bool:
    """A matched abbreviation ending in '.' at the end of the text also ends the sentence."""
    return match.group().endswith(".") and not match.string[match.end():].strip()


def _keep_initial_case(original: str, replacement: str) -> str:
    if original[:1].isupper() and replacement[:1].islower():
        return replacement[:1].upper() + replacement[1:]
    return replacement


DEFAULT_GLOSSARY_PATH = Path(__file__).resolve().parent.parent / "rules" / "mt_glossary.json"


# --------------------------------------------------------------------------
# Masking
# --------------------------------------------------------------------------

# Whole digit-bearing tokens (dates, doses, "1-0-1", "HbA1c", "7,2") are copied
# verbatim. A trailing sentence period stays outside the token.
_DIGIT_TOKEN = re.compile(r"[^\W\d_]*(?:\d[\d.,:/\-]*\d|\d)[^\W_]*")
_NUMBER = re.compile(r"(?<!XQ)(?<!\d)(?:\d[\d.,:/\-]*\d|\d)")
_PLACEHOLDER = re.compile(r"XQ(\d+)(?!\d)")


def clean_protected(protected: list[str] | tuple[str, ...]) -> list[str]:
    """Distinct non-trivial terms, longest first so overlapping terms nest correctly."""
    terms = {
        _CONTROL_CHARS.sub("", term).strip()
        for term in protected
        if term and len(_CONTROL_CHARS.sub("", term).strip()) >= 2
    }
    return sorted(terms, key=lambda term: (-len(term), term))[:MAX_PROTECTED_TERMS]


def _protected_pattern(protected: list[str]) -> re.Pattern[str] | None:
    if not protected:
        return None
    alternatives = "|".join(re.escape(term) for term in protected)
    return re.compile(r"(?<!\w)(?:" + alternatives + r")(?!\w)")


def protected_spans(text: str, protected: list[str]) -> list[tuple[int, int]]:
    pattern = _protected_pattern(protected)
    return [match.span() for match in pattern.finditer(text)] if pattern else []


def mask(text: str, protected: list[str], terms: list[tuple[int, int, str]] | None = None,
         numbers: bool = True) -> tuple[str, list[str]]:
    """Replace protected terms, glossary terms and digit-bearing tokens with XQ1..XQn.

    ``values[n-1]`` is what ``XQn`` is restored to: the verbatim source for
    names and numbers, the reviewed target rendering for glossary terms.
    """
    values: list[str] = []

    def placeholder(value: str) -> str:
        values.append(value)
        return f"XQ{len(values)}"

    def gap(piece: str) -> str:
        return _DIGIT_TOKEN.sub(lambda match: placeholder(match.group()), piece) if numbers else piece

    names = protected_spans(text, protected)
    spans: list[tuple[int, int, str]] = []
    # A glossary term may contain a name (``Frau Muster`` -> ``г-жа Muster``)
    # but never cut through one.
    for start, end, rendering in sorted(terms or [], key=lambda span: (span[0], -span[1])):
        if any(not (end <= left or start >= right) for left, right, _ in spans):
            continue
        if any(not (end <= left or start >= right) and not (start <= left and right <= end) for left, right in names):
            continue
        spans.append((start, end, rendering))
    spans += [(start, end, text[start:end]) for start, end in names
              if all(end <= left or start >= right for left, right, _ in spans)]
    pieces: list[str] = []
    cursor = 0
    for start, end, value in sorted(spans):
        pieces.append(gap(text[cursor:start]))
        pieces.append(placeholder(value))
        cursor = end
    pieces.append(gap(text[cursor:]))
    return "".join(pieces), values


def placeholders_valid(translated: str, count: int) -> bool:
    found = Counter(int(number) for number in _PLACEHOLDER.findall(translated))
    return found == Counter(range(1, count + 1))


def restore(translated: str, values: list[str]) -> str:
    """Single pass; ``(?!\\d)`` keeps XQ1 from matching inside XQ12."""

    def replace(match: re.Match[str]) -> str:
        index = int(match.group(1))
        return values[index - 1] if 1 <= index <= len(values) else match.group()

    return _PLACEHOLDER.sub(replace, translated)


def repair_numbers(source: str, translated: str) -> tuple[str, bool]:
    """Copy source number spellings into the translation in order.

    Applied only when both sides contain the same count of numeric tokens and
    each pair has the same number of digits (``2016`` -> ``2026``, ``2.3`` ->
    ``2,3``), so reordered numbers are never swapped. Digits inside ``XQn``
    placeholders are ignored. Returns ``(text, repaired_or_already_equal)``.
    """
    original = [match.group() for match in _NUMBER.finditer(source)]
    target = list(_NUMBER.finditer(translated))
    if len(original) != len(target):
        return translated, False
    for value, match in zip(original, target, strict=True):
        if value != match.group() and len(re.sub(r"\D", "", value)) != len(re.sub(r"\D", "", match.group())):
            return translated, False
    for value, match in reversed(list(zip(original, target, strict=True))):
        translated = translated[:match.start()] + value + translated[match.end():]
    return translated, True


# --------------------------------------------------------------------------
# Segmentation
# --------------------------------------------------------------------------

# Line breaks, page breaks, tabs and runs of 2+ spaces (table columns) are
# layout: they are copied literally and never sent to the model.
_LINE_SEPARATOR = re.compile(r"(\n|\f|\t+| {2,})")
_BULLET = re.compile(r"^\s*(?:[•·▪◦‣∙●○■□►▸➢✓–—*-]|\d{1,2}[.)])\s+")
_SENTENCE_BOUNDARY = re.compile(r"(?<=[.!?…])\s+(?=[\"“„«(\[]?[A-ZÄÖÜА-ЯЁІЇЄҐ])")
_ABBREVIATION_END = re.compile(
    r"(?:\b(?:Dr|Prof|Hr|Fr|St|Nr|ca|vs|etc|Mr|Mrs|Ms|Dipl|Med|med|Abt|Str|Tel|"
    r"г|гг|др|им|ул|д|т|с|п|проф|доц|вул|м)|\b[A-ZА-ЯЁІЇЄҐ]|\b\d{1,2}|\b[IVX]+|"
    r"\be\.g|\bi\.e|\bu\.a|\bт\.е|\bт\.д|\bт\.п)\.$"
)
_LETTER = re.compile(r"[^\W\d_]")


def split_sentences(text: str, protected: list[str] | None = None) -> list[tuple[str, str]]:
    """Return ``(sentence, following_whitespace)`` pairs that rejoin to ``text``.

    Handles Latin and Cyrillic sentence starts, skips common abbreviations,
    ordinal dates (``am 12. März``) and boundaries inside protected terms.
    Sentences longer than MAX_SEGMENT_CHARS are wrapped at spaces.
    """
    spans = protected_spans(text, protected or [])
    parts: list[tuple[str, str]] = []
    start = 0
    for boundary in _SENTENCE_BOUNDARY.finditer(text):
        previous = text[start:boundary.start()]
        if _ABBREVIATION_END.search(previous):
            continue
        if any(left < boundary.start() < right for left, right in spans):
            continue
        parts.append((previous, boundary.group()))
        start = boundary.end()
    parts.append((text[start:], ""))
    wrapped: list[tuple[str, str]] = []
    for sentence, gap in parts:
        if len(sentence) <= MAX_SEGMENT_CHARS:
            wrapped.append((sentence, gap))
            continue
        chunks = textwrap.wrap(sentence, width=MAX_SEGMENT_CHARS, break_long_words=False, break_on_hyphens=False)
        wrapped.extend((chunk, " ") for chunk in chunks[:-1])
        wrapped.append((chunks[-1], gap))
    return wrapped


@dataclass
class Segment:
    source: str          # after abbreviation expansion
    masked: str
    values: list[str]
    terms: list[tuple[int, int, str]]
    translated: str | None = None
    warning: bool = False
    lower_start: bool = False    # continues a rendered "Label:"; keep a lowercase start


_SALUTATION = re.compile(r"^(?:Sehr geehrte|Liebe[rs]?\b|Hallo\b|Guten Tag|Dear\b|Уважаем|Шановн|Дорог)", re.IGNORECASE)
_SENTENCE_END = re.compile(r"[.!?…]$")
_LINE_BREAK_HYPHEN = re.compile(r"[^\W\d_]-$")


def reflow(text: str, source_language: str, is_heading=lambda line: False) -> str:
    """Join lines that PDF extraction wrapped inside a sentence.

    Each output line is one block: a paragraph, heading, bullet item, table row
    or salutation. Blank lines and page breaks are kept. A line continues into
    the next when it does not end a sentence and the next line continues it:
    it starts lowercase, the line ends in a line-break hyphen (``fokal-`` +
    ``neurologisches`` -> ``fokal-neurologisches``), or the line is a long
    wrapped prose line (German: or ends in a lowercase word / comma).
    Headings, bullets, table rows (2+ spaces) and salutations never absorb an
    uppercase line.
    """
    pages = []
    for page in text.split("\f"):
        lines = page.split("\n")
        widths = [len(line.strip()) for line in lines if line.strip()]
        wide = max(widths, default=0)
        blocks: list[str] = []
        last = ""
        for raw in lines:
            line = raw.rstrip("\r")
            if blocks and _continues(blocks[-1], last, line, wide, source_language, is_heading):
                previous = blocks[-1].rstrip()
                glue = "" if _LINE_BREAK_HYPHEN.search(previous) else " "
                blocks[-1] = previous + glue + line.strip() + ("\r" if raw.endswith("\r") else "")
            else:
                blocks.append(raw)
            last = line.strip()
        pages.append("\n".join(_collapse_prose_spaces(block) for block in blocks))
    return "\f".join(pages)


def _collapse_prose_spaces(block: str) -> str:
    """Inside a sentence, 2+ spaces are extraction noise, not table columns."""
    if not _SENTENCE_END.search(block.rstrip()):
        return block
    lead = block[:len(block) - len(block.lstrip())]
    return lead + re.sub(r"(?<=\S) {2,}(?=\S)", " ", block[len(lead):])


# "Röntgen-Thorax vom 01.03.2017: ..." starts a new block even after a long line.
_LABEL = re.compile(r"^[A-ZÄÖÜА-ЯЁІЇЄҐ](?:(?!\.\s)[^:!?]){0,45}:(?:\s|$)")


def _continues(block: str, last: str, line: str, wide: int, source_language: str, is_heading) -> bool:
    previous = block.strip()
    current = line.strip()
    if not previous or not current or _BULLET.match(line) or is_heading(current) or is_heading(previous):
        return False
    if _SALUTATION.match(previous) and previous.endswith(","):
        return False
    if _LINE_BREAK_HYPHEN.search(previous) and current[0].isalpha():
        return True
    if current[0].islower():
        return True
    if _SENTENCE_END.search(previous) or "  " in last or "\t" in last or _LABEL.match(current):
        return False
    # The last physical line decides whether this was a wrapped prose line.
    long_line = wide >= 50 and len(last) >= 0.6 * wide
    if previous.endswith(":"):
        return long_line and current[0].isdigit()
    if previous.endswith(","):
        return True
    last_word = re.findall(r"[^\W\d_]+", last)[-1:] or [""]
    if source_language == "de" and last_word[0][:1].islower() and wide >= 50 and len(last) >= 0.4 * wide:
        return True
    return long_line and not current[0].isdigit()


# Names after titles/salutations, German street addresses and postcode + city
# are protected automatically (verbatim), in addition to the caller's list.
# Names never span a line break.
_NAME = r"(?:[A-ZÄÖÜ]\. ?)*[A-ZÄÖÜ][a-zäöüß]+(?:-[A-ZÄÖÜ][a-zäöüß]+)?"
_TITLED_NAME = re.compile(
    r"\b(?:Frau|Herrn?|Fr\.|Hr\.|Dr\.|Prof\.|PD|Mr\.|Mrs\.|Ms\.)"
    r"(?: +(?:Dr\.|Prof\.|med\.|dent\.|rer\. ?nat\.))*"
    r" +(?!(?:Kolleg(?:in|e|en)|Doktor|Professor|Patient(?:in)?|Ober(?:arzt|ärztin)|Chef(?:arzt|ärztin))\b)"
    r"(" + _NAME + r"(?: " + _NAME + r"(?=[\s,.;:)]|$))?|[A-ZÄÖÜ]\.)"
)
_STREET = re.compile(
    r"\b[A-ZÄÖÜ][\wäöüß-]*(?:straße|strasse|str\.|weg|gasse|platz|allee|ring|damm|ufer|chaussee)"
    r" \d{1,4} ?[a-z]?\b"
)
_POSTCODE_CITY = re.compile(r"\b\d{5} [A-ZÄÖÜ][\wäöüß-]*(?:(?:am|an der|im|in der) [A-ZÄÖÜ][\wäöüß-]*)?")


def auto_protected(text: str, source_language: str) -> list[str]:
    if source_language not in ("de", "en"):
        return []
    found = {match.group(1).strip() for match in _TITLED_NAME.finditer(text)}
    found |= {match.group().strip() for match in _STREET.finditer(text)}
    found |= {match.group().strip() for match in _POSTCODE_CITY.finditer(text)}
    return sorted(found)[:MAX_AUTO_PROTECTED]


def symbol_pattern(symbols: set[str]) -> re.Pattern[str] | None:
    """Tokens containing characters the models cannot encode (``°C``, ``μL``, ``®``)."""
    if not symbols:
        return None
    klass = "[" + "".join(re.escape(char) for char in sorted(symbols)) + "]"
    return re.compile(r"(?:[^\W_][\w.,/]*)?(?:" + klass + r"+[^\W_]*)+")


def plan(text: str, source_language: str, target_language: str, protected: list[str],
         glossary: Glossary, symbols: re.Pattern[str] | None = None) -> tuple[list[str | Segment], list[Segment]]:
    """Split text into literal separators/whitespace and translatable segments."""
    layout: list[str | Segment] = []
    segments: list[Segment] = []
    for piece in _LINE_SEPARATOR.split(text):
        if not piece or _LINE_SEPARATOR.fullmatch(piece):
            layout.append(piece)
            continue
        stripped = piece.strip()
        if not stripped:
            layout.append(piece)
            continue
        bullet = _BULLET.match(piece)
        lead = bullet.group() if bullet else piece[:len(piece) - len(piece.lstrip())]
        stripped = piece[len(lead):].strip()
        trail = piece[len(piece.rstrip()):]
        layout.append(lead)
        heading = glossary.heading(stripped, source_language, target_language)
        if heading is not None or not stripped:
            layout.append(heading or "")
            layout.append(trail)
            continue
        expanded = _expand_outside_protected(
            stripped, source_language, protected, glossary, target_language=target_language,
        )
        for sentence, gap in split_sentences(expanded, protected):
            for item in _segments(sentence, source_language, target_language, protected, glossary, symbols):
                if isinstance(item, Segment):
                    segments.append(item)
                layout.append(item)
            layout.append(gap)
        layout.append(trail)
    return layout, segments


def _segments(sentence: str, source_language: str, target_language: str, protected: list[str],
              glossary: Glossary, symbols: re.Pattern[str] | None) -> list[str | Segment]:
    terms = glossary.term_spans(sentence, source_language, target_language)
    terms += glossary.title_span(sentence, protected, source_language, target_language)
    # "Pulmo: ..." -> the rendered label is literal; the models turn a colon right
    # after a placeholder into "⁇" or drop the placeholder.
    for start, end, rendering in terms:
        label = re.match(r":\s*", sentence[end:])
        if start == 0 and label and sentence[end + label.end():].strip():
            rest = sentence[end + label.end():]
            head = _match_initial_case(sentence, rendering) + ":" + label.group()[1:]
            tail = _segments(rest, source_language, target_language, protected, glossary, symbols)
            for item in tail[:1]:
                if isinstance(item, Segment):
                    item.lower_start = rest[:1].islower()
            return [head, *tail]
    if symbols is not None:
        terms += [(match.start(), match.end(), match.group()) for match in symbols.finditer(sentence)]
    masked, values = mask(sentence, protected, terms)
    segment = Segment(sentence, masked, values, terms)
    if not _LETTER.search(_PLACEHOLDER.sub("", masked)):
        # Only names, numbers, glossary terms and punctuation.
        return [_match_initial_case(sentence, restore(masked, values))]
    return [segment]


def _expand_outside_protected(
    text: str,
    source_language: str,
    protected: list[str],
    glossary: Glossary,
    *,
    target_language: str | None = None,
) -> str:
    pieces: list[str] = []
    cursor = 0
    for start, end in protected_spans(text, protected):
        pieces.append(glossary.expand(text[cursor:start], source_language, target_language))
        pieces.append(text[start:end])
        cursor = end
    pieces.append(glossary.expand(text[cursor:], source_language, target_language))
    return "".join(pieces)


# --------------------------------------------------------------------------
# Engine
# --------------------------------------------------------------------------

@dataclass(frozen=True)
class TranslationResult:
    text: str
    detected_source_language: str
    characters: int
    warnings: int


class MTEngine:
    def __init__(self, backend: Backend, glossary: Glossary | None = None,
                 routes: dict[tuple[str, str], str] | None = None) -> None:
        self.backend = backend
        self.glossary = glossary if glossary is not None else Glossary.load(DEFAULT_GLOSSARY_PATH)
        self.routes = routes if routes is not None else parse_model_routes(os.environ.get("MT_MODEL_ROUTES"))
        self._missing_routes: set[str] = set()
        self._missing_routes_lock = threading.Lock()

    def hops(self, source: str, target: str) -> list[Hop]:
        """Baseline route, with a configured model override for a direct pair.

        A routed model that is not installed falls back to the baseline model
        (warned once per model), so a missing package never fails a request.
        """
        hops = route(source, target)
        model = self.routes.get((source, target))
        if model is None or len(hops) != 1:
            return hops
        if not self.backend.available(model):
            should_warn = False
            with self._missing_routes_lock:
                if model not in self._missing_routes:
                    self._missing_routes.add(model)
                    should_warn = True
            if should_warn:
                _log.warning("MT route %s>%s: model %s unavailable, using baseline %s",
                             source, target, model, hops[0].model)
            return hops
        return [Hop(model, hops[0].tag)]

    def translate(self, text: str, source_language: str | None, target_language: str,
                  protected: list[str] | tuple[str, ...] = (), *,
                  deadline: float | None = None,
                  glossary_entries: list[object] | tuple[object, ...] | None = None) -> TranslationResult:
        if len(text) > MAX_SOURCE_CHARS:
            raise TooLarge()
        sanitized = _CONTROL_CHARS.sub("", text)
        if not sanitized.strip():
            raise EmptyText()
        if target_language not in LANGUAGES or (source_language is not None and source_language not in LANGUAGES):
            raise UnsupportedLanguage()
        _check_deadline(deadline)
        source = source_language or detect_language(sanitized)
        hops = self.hops(source, target_language)
        for hop in hops:
            if not self.backend.available(hop.model):
                raise ModelUnavailable(hop.model)

        active_glossary = self.glossary.with_overrides(glossary_entries) if glossary_entries else self.glossary
        flowed = reflow(sanitized, source, lambda line: active_glossary.is_heading(line, source))
        names = clean_protected(list(protected) + auto_protected(flowed, source))
        symbols = symbol_pattern(self._unencodable(hops, flowed))
        layout, segments = plan(flowed, source, target_language, names, active_glossary, symbols)
        if len(segments) > MAX_SEGMENTS:
            raise TooLarge()
        self._translate_segments(segments, hops, names, deadline=deadline)
        for segment in segments:
            repaired = active_glossary.repair(segment.source, segment.translated or "", target_language)
            segment.translated = _match_initial_case(segment.source, repaired)
            first = re.match(r"([^\W\d_])([^\W\d_]*)", segment.translated)
            if segment.lower_start and first and first.group(1).isupper() and first.group(2).islower():
                segment.translated = segment.translated[0].lower() + segment.translated[1:]
        output = "".join(item if isinstance(item, str) else (item.translated or "") for item in layout)
        if len(output) > MAX_OUTPUT_CHARS:
            raise TranslationError("output_too_large")
        return TranslationResult(output, source, len(sanitized), sum(segment.warning for segment in segments))

    def _unencodable(self, hops: list[Hop], text: str) -> set[str]:
        check = getattr(self.backend, "unencodable", None)
        if check is None:
            return set()
        # Only the first hop sees the source text; later hops (the English
        # pivot for ru<->uk) receive model output, so checking the source
        # against their vocabulary would mask every Cyrillic letter.
        chars = {char for char in text if not char.isspace()}
        return set(check(hops[0].model, chars)) if hops else set()

    def _run(self, hops: list[Hop], texts: list[str], beam_size: int,
             deadline: float | None = None) -> list[str]:
        supports_deadline = bool(getattr(self.backend, "_supports_deadline", False))
        for hop in hops:
            if not texts:
                break
            _check_deadline(deadline)
            if supports_deadline:
                texts = self.backend.translate(hop.model, texts, hop.tag, beam_size, deadline=deadline)  # type: ignore[call-arg]
            else:
                texts = self.backend.translate(hop.model, texts, hop.tag, beam_size)
        return texts

    def _translate_segments(self, segments: list[Segment], hops: list[Hop], protected: list[str],
                            deadline: float | None = None) -> None:
        pending = segments
        for beam in (DEFAULT_BEAM, RETRY_BEAM):
            if not pending:
                return
            _check_deadline(deadline)
            outputs = self._run(hops, [segment.masked for segment in pending], beam, deadline=deadline)
            failed: list[Segment] = []
            for segment, output in zip(pending, outputs, strict=True):
                if placeholders_valid(output, len(segment.values)) and not _has_unknown(segment.source, output):
                    segment.translated = restore(output, segment.values)
                else:
                    failed.append(segment)
            pending = failed
        if not pending:
            return
        _check_deadline(deadline)
        # Fallback 1: keep names and glossary terms masked but let the model see
        # the numbers, then copy source number spellings back in order.
        light = [mask(segment.source, protected, segment.terms, numbers=False) for segment in pending]
        outputs = self._run(hops, [masked for masked, _ in light], DEFAULT_BEAM, deadline=deadline)
        remaining: list[Segment] = []
        for segment, (masked, values), output in zip(pending, light, outputs, strict=True):
            segment.warning = True
            if placeholders_valid(output, len(values)) and not _has_unknown(segment.source, output):
                segment.translated = restore(repair_numbers(masked, output)[0], values)
            else:
                remaining.append(segment)
        if not remaining:
            return
        _check_deadline(deadline)
        # Fallback 2: only names and unencodable symbols masked; glossary terms
        # go to the model as words (a term placeholder can be what gets dropped).
        verbatim = [
            mask(segment.source, protected,
                 [span for span in segment.terms if segment.source[span[0]:span[1]] == span[2]], numbers=False)
            for segment in remaining
        ]
        outputs = self._run(hops, [masked for masked, _ in verbatim], DEFAULT_BEAM, deadline=deadline)
        unmasked: list[Segment] = []
        for segment, (masked, values), output in zip(remaining, verbatim, outputs, strict=True):
            if placeholders_valid(output, len(values)) and not _has_unknown(segment.source, output):
                segment.translated = restore(repair_numbers(masked, output)[0], values)
            else:
                unmasked.append(segment)
        remaining = unmasked
        if not remaining:
            return
        _check_deadline(deadline)
        # Fallback 3: fully unmasked translation with the same number repair.
        outputs = self._run(hops, [segment.source for segment in remaining], DEFAULT_BEAM, deadline=deadline)
        for segment, output in zip(remaining, outputs, strict=True):
            # Never emit the SentencePiece unknown marker or a translated name:
            # keep the (reviewable) source sentence instead.
            names = [name for name in protected if name in segment.source]
            if _has_unknown(segment.source, output) or any(name not in output for name in names):
                segment.translated = segment.source
            else:
                segment.translated = repair_numbers(segment.source, output)[0]


UNKNOWN_MARK = "⁇"


def _has_unknown(source: str, output: str) -> bool:
    return UNKNOWN_MARK in output and UNKNOWN_MARK not in source


# --------------------------------------------------------------------------
# CTranslate2 backend (lazy imports: unit tests and CI do not need the models)
# --------------------------------------------------------------------------

def _env_int(name: str, default: int) -> int:
    try:
        return max(1, int(os.environ.get(name, default)))
    except ValueError:
        return default


def _env_number(name: str, default: float, minimum: float = 0) -> float:
    try:
        return max(minimum, float(os.environ.get(name, default)))
    except ValueError:
        return default


@dataclass(frozen=True)
class DecodeGuard:
    """CTranslate2 decoding limits against runaway output.

    ``disable_unk`` keeps the model from emitting ``<unk>`` (decoded as "⁇")
    for characters its vocabulary lacks (the tc-big models do this for "–",
    "„", "ґ", "°" ...). The output length is capped relative to the source:
    ``min(max_length, ratio * source_tokens + extra)``.

    ``no_repeat_ngram_size`` blocks a token n-gram from repeating. Applied to
    every sentence it corrupts clinical text that legitimately repeats short
    token sequences ("140 mmol/l, 4,1 mmol/l" became "ммоль/1л", "mg/dl" became
    "мг/л", "1-0-0" became "10-0"), so by default (``repeat_mode="loop"``) it is
    only used to re-decode a sentence whose first output is a runaway: an
    n-gram (n <= 4) repeated ``loop_repeats`` times in a row, or output that
    reached the length cap. ``repeat_mode="always"`` blocks on every decode,
    ``"off"`` never. Environment: ``MT_DISABLE_UNK`` (1/0),
    ``MT_NO_REPEAT_NGRAM``, ``MT_NO_REPEAT_MODE``, ``MT_MAX_LENGTH_RATIO``,
    ``MT_MAX_LENGTH_EXTRA``, ``MT_MAX_DECODING_LENGTH``.
    """

    disable_unk: bool = True
    no_repeat_ngram_size: int = 3
    repeat_mode: str = "loop"
    length_ratio: float = 1.5
    length_extra: int = 10
    max_length: int = 512
    loop_repeats: int = 4

    @classmethod
    def from_env(cls) -> "DecodeGuard":
        default = cls()
        mode = os.environ.get("MT_NO_REPEAT_MODE", default.repeat_mode).strip().lower()
        return cls(
            disable_unk=os.environ.get("MT_DISABLE_UNK", "1").strip().lower() not in ("0", "false", "no", "off"),
            no_repeat_ngram_size=int(_env_number("MT_NO_REPEAT_NGRAM", default.no_repeat_ngram_size)),
            repeat_mode=mode if mode in ("loop", "always", "off") else default.repeat_mode,
            length_ratio=_env_number("MT_MAX_LENGTH_RATIO", default.length_ratio, 0.5),
            length_extra=int(_env_number("MT_MAX_LENGTH_EXTRA", default.length_extra)),
            max_length=int(_env_number("MT_MAX_DECODING_LENGTH", default.max_length, 1)),
        )

    def max_decoding_length(self, source_tokens: int) -> int:
        return max(1, min(self.max_length, int(self.length_ratio * source_tokens) + self.length_extra))

    def options(self, batch: list[list[str]], block_repeats: bool = False) -> dict[str, object]:
        """``translate_batch`` keyword arguments; the cap follows the longest source."""
        longest = max((len(tokens) for tokens in batch), default=0)
        block = self.repeat_mode == "always" or (block_repeats and self.repeat_mode == "loop")
        return {
            "disable_unk": self.disable_unk,
            "no_repeat_ngram_size": self.no_repeat_ngram_size if block else 0,
            "max_decoding_length": self.max_decoding_length(longest),
        }

    def runaway(self, tokens: list[str], cap: int) -> bool:
        """Output that hit the length cap or repeats one n-gram ``loop_repeats`` times in a row."""
        if len(tokens) >= cap:
            return True
        repeats = max(2, self.loop_repeats)
        for size in range(1, 5):
            for start in range(len(tokens) - size * repeats + 1):
                gram = tokens[start:start + size]
                if all(tokens[start + k * size:start + (k + 1) * size] == gram for k in range(1, repeats)):
                    return True
        return False

    def retries(self) -> bool:
        return self.repeat_mode == "loop" and self.no_repeat_ngram_size > 0


def _load_vocabularies(directory: Path) -> tuple[frozenset[str] | None, frozenset[str] | None]:
    """Source and target token sets of a converted CTranslate2 model (None if absent)."""
    def read(stem: str) -> frozenset[str] | None:
        for suffix in (".json", ".txt"):
            path = directory / f"{stem}{suffix}"
            if path.is_file():
                text = path.read_text(encoding="utf-8")
                return frozenset(json.loads(text) if suffix == ".json" else text.splitlines())
        return None

    shared = read("shared_vocabulary")
    if shared is not None:
        return shared, shared
    return read("source_vocabulary"), read("target_vocabulary")


class CTranslate2Backend:
    """LRU of loaded OPUS-MT models converted to CTranslate2 int8.

    Each model directory holds the CT2 files plus ``source.spm`` and
    ``target.spm``. One lock per model serializes inference so CPU use stays
    bounded by ``MT_THREADS`` per loaded model.
    """

    _supports_deadline = True

    def __init__(self, model_dir: Path | None = None, max_loaded: int | None = None, threads: int | None = None,
                 guard: DecodeGuard | None = None, extra_model_dir: Path | str | None = None) -> None:
        self.model_dir = Path(model_dir or os.environ.get("MT_MODEL_DIR", "/app/mt-models"))
        # Optional read-only directory with additional (e.g. fine-tuned) models,
        # selected through MT_MODEL_ROUTES. Consulted only for names that are
        # not installed in model_dir, so it can never shadow a baseline model.
        extra = extra_model_dir if extra_model_dir is not None else os.environ.get("MT_EXTRA_MODEL_DIR")
        self.extra_model_dir = Path(extra) if extra else None
        self.max_loaded = max_loaded or _env_int("MT_MAX_LOADED_MODELS", 2)
        self.threads = threads or _env_int("MT_THREADS", 2)
        self.guard = guard or DecodeGuard.from_env()
        self._vocab: dict[str, tuple[frozenset[str] | None, frozenset[str] | None]] = {}
        self._loaded: OrderedDict[str, tuple[object, object, object, threading.Lock]] = OrderedDict()
        self._registry_lock = threading.Lock()
        self._spm: dict[str, tuple[object, object]] = {}

    @staticmethod
    def _contained(base: Path, candidate: Path) -> bool:
        try:
            resolved_base = base.resolve()
            resolved_candidate = candidate.resolve()
        except OSError:
            return False
        return resolved_candidate.is_relative_to(resolved_base)

    @classmethod
    def _complete(cls, directory: Path, base: Path | None = None) -> bool:
        if base is not None and not cls._contained(base, directory):
            return False
        for name in ("model.bin", "source.spm", "target.spm"):
            artifact = directory / name
            if not artifact.is_file():
                return False
            if base is not None and not cls._contained(base, artifact):
                return False
        return True

    def directory(self, model: str) -> Path:
        """``model_dir/<model>``; ``extra_model_dir/<model>`` only if the former is not installed."""
        if not _MODEL_NAME.fullmatch(model):
            raise ModelUnavailable(model)
        primary = self.model_dir / model
        if self._complete(primary, self.model_dir):
            return primary
        if self.extra_model_dir is not None:
            extra = self.extra_model_dir / model
            if self._complete(extra, self.extra_model_dir):
                return extra
        if not self._contained(self.model_dir, primary):
            raise ModelUnavailable(model)
        return primary

    def available(self, model: str) -> bool:
        if not _MODEL_NAME.fullmatch(model):
            return False
        primary = self.model_dir / model
        if self._complete(primary, self.model_dir):
            return True
        if self.extra_model_dir is not None:
            extra = self.extra_model_dir / model
            if self._complete(extra, self.extra_model_dir):
                return True
        return False

    def _tokenizers(self, model: str) -> tuple[object, object]:
        """SentencePiece models only (small); cached independently of the LRU."""
        with self._registry_lock:
            entry = self._spm.get(model)
            if entry is None:
                import sentencepiece

                directory = self.directory(model)
                entry = (
                    sentencepiece.SentencePieceProcessor(model_file=str(directory / "source.spm")),
                    sentencepiece.SentencePieceProcessor(model_file=str(directory / "target.spm")),
                )
                self._spm[model] = entry
            return entry

    def _vocabularies(self, model: str) -> tuple[frozenset[str] | None, frozenset[str] | None]:
        with self._registry_lock:
            entry = self._vocab.get(model)
            if entry is None:
                entry = _load_vocabularies(self.directory(model))
                self._vocab[model] = entry
            return entry

    def unencodable(self, model: str, chars: set[str]) -> set[str]:
        """Characters the model would turn into unk or change by normalization.

        Letters are checked against the source vocabulary only (the target
        vocabulary legitimately lacks the source script); symbols and digits
        must survive both, because the model copies them into the output. A
        symbol whose SentencePiece pieces are missing from the model vocabulary
        (e.g. "°", "–", "±" in the tc-big models) also counts: the model sees
        it as ``<unk>``. Letters are not held to that stricter test, so a
        missing letter such as "ґ" is never masked in the middle of a word.
        """
        source, target = self._tokenizers(model)
        source_vocab, target_vocab = self._vocabularies(model)
        unknown: set[str] = set()
        for char in chars:
            checks = ((source, None),) if char.isalpha() else ((source, source_vocab), (target, target_vocab))
            for processor, vocab in checks:
                ids = processor.encode(char)
                if processor.unk_id() in ids or processor.decode(ids) != char:
                    unknown.add(char)
                    break
                if vocab is not None:
                    # Word-initial pieces ("▁–") and the bare piece used inside
                    # a word ("38,7°C") must both be known to the model.
                    pieces = processor.encode(char, out_type=str)
                    if processor.piece_to_id(char) != processor.unk_id():
                        pieces.append(char)
                    if any(piece not in vocab for piece in pieces):
                        unknown.add(char)
                        break
        return unknown

    def _get(self, model: str) -> tuple[object, object, object, threading.Lock]:
        with self._registry_lock:
            entry = self._loaded.get(model)
            if entry is not None:
                self._loaded.move_to_end(model)
                return entry
            if not self.available(model):
                raise ModelUnavailable(model)
            import ctranslate2
            import sentencepiece

            directory = self.directory(model)
            translator = ctranslate2.Translator(
                str(directory), device="cpu", compute_type="int8",
                inter_threads=1, intra_threads=self.threads,
            )
            source = sentencepiece.SentencePieceProcessor(model_file=str(directory / "source.spm"))
            target = sentencepiece.SentencePieceProcessor(model_file=str(directory / "target.spm"))
            self._spm.setdefault(model, (source, target))
            entry = (translator, source, target, threading.Lock())
            self._loaded[model] = entry
            # An evicted model stays alive while an in-flight request holds it.
            while len(self._loaded) > self.max_loaded:
                self._loaded.popitem(last=False)
            return entry

    def translate(self, model: str, texts: list[str], tag: str | None, beam_size: int, *,
                  deadline: float | None = None) -> list[str]:
        if not texts:
            return []
        _check_deadline(deadline)
        translator, source, target, lock = self._get(model)
        prefix = [tag] if tag else []
        # "</s>" is required: without it the tc-big models repeat phrases.
        batch = [prefix + source.encode(text, out_type=str) + ["</s>"] for text in texts]
        # Sentences of similar length share a batch, so the length cap of the
        # decode guard follows each sentence closely.
        order = sorted(range(len(batch)), key=lambda index: len(batch[index]))
        outputs: list[str] = [""] * len(batch)
        if deadline is None:
            lock.acquire()
        else:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not lock.acquire(timeout=remaining):
                raise TranslationTimeout()
        try:
            for start in range(0, len(order), 16):
                _check_deadline(deadline)
                indices = order[start:start + 16]
                chunk = [batch[index] for index in indices]
                options = self.guard.options(chunk)
                results = translator.translate_batch(chunk, beam_size=beam_size, max_batch_size=16, **options)
                hypotheses = [result.hypotheses[0] for result in results]
                runaway = [k for k, tokens in enumerate(hypotheses)
                           if self.guard.retries() and self.guard.runaway(tokens, options["max_decoding_length"])]
                if runaway:
                    _check_deadline(deadline)
                    again = [chunk[k] for k in runaway]
                    retried = translator.translate_batch(
                        again, beam_size=beam_size, max_batch_size=16, **self.guard.options(again, block_repeats=True),
                    )
                    for k, result in zip(runaway, retried, strict=True):
                        hypotheses[k] = result.hypotheses[0]
                for index, tokens in zip(indices, hypotheses, strict=True):
                    outputs[index] = target.decode(tokens)
        finally:
            lock.release()
        return outputs


_default_engine: MTEngine | None = None
_default_lock = threading.Lock()


def default_engine() -> MTEngine:
    global _default_engine
    with _default_lock:
        if _default_engine is None:
            _default_engine = MTEngine(CTranslate2Backend())
        return _default_engine
