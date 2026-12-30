"""Spells print the Latin recognition model sees but cannot read.

The model leaves the text of such a box empty, or writes Latin letters of the same
shape. On a page with many empty boxes every box is read once more by the model for
East Slavic languages. Numbers stay as the Latin model read them.
"""

from __future__ import annotations

from collections.abc import Callable
import re
from typing import Any

CYRILLIC_RECOGNITION_MODEL = "eslav_PP-OCRv5_mobile_rec"
_UNKNOWN_SHARE = 0.08
_CYRILLIC = re.compile(r"[А-Яа-яЁёІіЇїЄєҐґ]")
# These stand in both alphabets: «МСV» is no Russian word.
_ONLY_CYRILLIC = re.compile(r"[БГДЖЗИЙЛПФЦЧШЩЪЫЬЭЮЯбвгджзийклмнптфцчшщъыьэюяЁёІЇїЄєҐґ]")


def spelled_payload(payload: dict[str, Any], image: Any, recognize: Callable[[list[Any]], list[tuple[str, float]]]) -> dict[str, Any]:
    """The result of a page with its Cyrillic words; the payload itself on any other page."""

    texts, boxes = list(payload.get("rec_texts") or []), list(payload.get("rec_boxes") or [])
    if image is None or len(texts) != len(boxes) or sum(not str(text).strip() for text in texts) <= _UNKNOWN_SHARE * len(texts):
        return payload
    height, width = image.shape[:2]
    places, crops = [], []
    for index, box in enumerate(boxes):
        if re.fullmatch(r"[\d\s.,<>=()+–-]*\d[\d\s.,<>=()+–-]*%?|%", str(texts[index]).strip()):
            # Numbers, norms and «%» are read well already.
            continue
        left, top, right, bottom = (int(value) for value in box[:4])
        crop = image[max(0, top) : min(height, bottom), max(0, left) : min(width, right)]
        if crop.shape[0] > 3 and crop.shape[1] > 3:
            places.append(index)
            crops.append(crop)
    scores = list(payload.get("rec_scores") or [0.0] * len(texts))
    for index, (text, score) in zip(places, recognize(crops), strict=True):
        if _belongs(str(texts[index]), text):
            texts[index], scores[index] = _one_alphabet(text), score
        elif str(texts[index]).strip() == "ACT":
            texts[index] = "АСТ"
    return {**payload, "rec_texts": texts, "rec_scores": scores}


# Latin letters that look like Cyrillic ones, as a small or a cursive print shows them.
_ALIKE = str.maketrans("ABCEHKMOPTXYacekmoprtuxyn", "АВСЕНКМОРТХУасекморгтихуп")


def _one_alphabet(text: str) -> str:
    """«TTг» is «ТТг»: a word is written in one alphabet; «MCV» and «HbA1c» stay."""

    def word(match: re.Match[str]) -> str:
        letters = match[0]
        return letters.translate(_ALIKE) if _CYRILLIC.search(letters) and re.search(r"[A-Za-z]", letters) else letters

    return re.sub(r"[^\W\d_]+", word, text)


def _belongs(latin: str, slavic: str) -> bool:
    if not slavic.strip():
        return False
    if not latin.strip():
        return True
    return bool(_CYRILLIC.search(slavic) and _ONLY_CYRILLIC.search(slavic))


class CyrillicRecognizer:
    """The model, loaded with the first page that needs it."""

    def __init__(self, cpu_threads: int) -> None:
        self._cpu_threads = max(1, cpu_threads)
        self._model: Any = None

    def __call__(self, crops: list[Any]) -> list[tuple[str, float]]:
        if self._model is None:
            from paddleocr import TextRecognition

            self._model = TextRecognition(
                model_name=CYRILLIC_RECOGNITION_MODEL, device="cpu", enable_mkldnn=False, cpu_threads=self._cpu_threads
            )
        found = []
        for result in self._model.predict(crops, batch_size=8):
            value = result.json
            value = value.get("res", value)
            found.append((str(value.get("rec_text") or ""), float(value.get("rec_score") or 0.0)))
        return found


def preprocessed_image(result: Any) -> Any:
    """The upright, flattened page the boxes were measured on."""
    try:
        return result["doc_preprocessor_res"]["output_img"]
    except (KeyError, TypeError):
        return None
