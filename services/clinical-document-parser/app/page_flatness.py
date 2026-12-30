"""Whether the lines of a page run straight.

Flattening helps a photo of a bent sheet. On a sheet that lies flat it may push one
side of a table against the other by a whole row, so a flat page is read as it lies.
"""

from __future__ import annotations

from collections.abc import Sequence
from statistics import median


def lies_flat(boxes: Sequence[Sequence[float]]) -> bool:
    """``boxes``: left, top, right, bottom of every piece of print."""

    print_ = [tuple(float(value) for value in box[:4]) for box in boxes if box[3] > box[1] and box[2] > box[0]]
    if len(print_) < 4:
        return True
    height = median(bottom - top for _, top, _, bottom in print_)
    width = max(box[2] for box in print_) - min(box[0] for box in print_)
    # A long line that bends or leans needs a taller box than a short word.
    long = [bottom - top for left, top, right, bottom in print_ if right - left > 0.4 * width]
    short = [bottom - top for left, top, right, bottom in print_ if right - left < 0.25 * width]
    if len(long) >= 3 and len(short) >= 3 and median(long) > 1.45 * median(short):
        return False
    runs = [run for run in _runs(sorted(print_), height) if run[-1][0] - run[0][0] > 0.45 * width]
    if len(runs) < 5:
        return True
    leans = [(_middle(run[-1]) - _middle(run[0])) / (run[-1][0] - run[0][0]) for run in runs]
    lean = median(leans)
    bends = sorted(
        max(abs(_middle(box) - _middle(run[0]) - lean * (box[0] - run[0][0])) for box in run) for run in runs
    )
    return bends[len(bends) // 2] < 0.3 * height and bends[int(len(bends) * 0.85)] < 0.55 * height


def _middle(box: Sequence[float]) -> float:
    return (box[1] + box[3]) / 2


def _runs(boxes: list[tuple[float, ...]], height: float) -> list[list[tuple[float, ...]]]:
    """Pieces that follow each other to the right, each beside the last."""

    runs: list[list[tuple[float, ...]]] = []
    for box in boxes:
        beside = [run for run in runs if run[-1][2] <= box[0] + height and abs(_middle(run[-1]) - _middle(box)) < 0.6 * height + 0.03 * (box[0] - run[-1][0])]
        if beside:
            min(beside, key=lambda run: abs(_middle(run[-1]) - _middle(box))).append(box)
        else:
            runs.append([box])
    return runs
