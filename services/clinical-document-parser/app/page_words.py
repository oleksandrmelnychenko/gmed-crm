"""The words of a page with their places, handed from the recognition to the table reader.

They exist only while a document is read: stored drafts keep places without text.
"""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True, slots=True)
class PageWord:
    text: str
    left: float
    top: float
    right: float
    bottom: float
    confidence: float | None = None

    @property
    def middle(self) -> float:
        return (self.top + self.bottom) / 2

    def scaled(self, across: float, down: float) -> PageWord:
        return PageWord(self.text, self.left * across, self.top * down, self.right * across, self.bottom * down, self.confidence)


@dataclass(frozen=True, slots=True)
class PageWords:
    page_number: int
    words: tuple[PageWord, ...]
    # The same page read once more by another engine.
    second: tuple[PageWord, ...] = ()
