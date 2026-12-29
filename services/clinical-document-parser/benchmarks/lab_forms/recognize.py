"""Reads every picture once with the configured recognition and keeps what it saw.

Runs inside the reader's own image, so that the measurement sees what production sees:

    PARSER_TABLE_READER=shadow python -m benchmarks.lab_forms.recognize DIR --part 0 --parts 4
"""

from __future__ import annotations

import argparse
import json
import time
from dataclasses import asdict
from pathlib import Path


def main() -> None:
    from app import extraction

    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("--part", type=int, default=0)
    parser.add_argument("--parts", type=int, default=1)
    arguments = parser.parse_args()

    for index, path in enumerate(sorted([*arguments.folder.glob("*.png"), *arguments.folder.glob("*.pdf")])):
        if index % arguments.parts != arguments.part:
            continue
        started = time.monotonic()
        result = extraction.extract_document(path.read_bytes(), "application/pdf" if path.suffix == ".pdf" else "image/png", prefer_ocr_for_scan_pdf=True)
        path.with_suffix(".seen.json").write_text(json.dumps({
            "seconds": round(time.monotonic() - started, 1), "text": result.text, "metadata": asdict(result.metadata), "page_words": [asdict(page) for page in result.page_words],
        }, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    main()
