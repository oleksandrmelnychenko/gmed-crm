"""Host-side/local installer for the pinned TranslateGemma 4B GGUF model.

The runtime container has no internet egress and mounts the downloaded directory
read-only at ``/app/mt-models-llm``. Every download is verified against its
pinned Git LFS SHA-256 checksum and exact byte size before being moved into
place atomically.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import tempfile
from urllib.request import Request, urlopen

from .mt_llm import DEFAULT_LLM_QUANT, TRANSLATEGEMMA_MODELS, GGUFModelSpec

NOTICE_TEXT = """TranslateGemma 4B IT (GGUF) — Offline Machine Translation Model
================================================================

Base model: Google TranslateGemma 4B IT (google/translategemma-4b-it)
GGUF package: {repo} ({filename})
SHA-256: {sha256}
License: Gemma Terms of Use (https://ai.google.dev/gemma/terms)

Gemma is provided under and subject to the Gemma Terms of Use found at
ai.google.dev/gemma/terms. Translations produced with this model are
unreviewed drafts and must be checked by a human before clinical use.
"""

CHUNK_BYTES = 4 * 1024 * 1024


def _sha256_file(path: Path) -> tuple[str, int]:
    digest = hashlib.sha256()
    total = 0
    with path.open("rb") as handle:
        while True:
            chunk = handle.read(CHUNK_BYTES)
            if not chunk:
                break
            digest.update(chunk)
            total += len(chunk)
    return digest.hexdigest(), total


def _download_to(url: str, destination: Path, expected_size: int) -> tuple[str, int]:
    req = Request(url, headers={"User-Agent": "gmed-mt-installer/1.0"})
    digest = hashlib.sha256()
    total = 0
    with urlopen(req, timeout=600) as response, destination.open("wb") as output:
        while True:
            chunk = response.read(CHUNK_BYTES)
            if not chunk:
                break
            total += len(chunk)
            if total > expected_size + 1024 * 1024:
                raise ValueError(f"Download exceeded expected size ({expected_size} bytes)")
            digest.update(chunk)
            output.write(chunk)
    return digest.hexdigest(), total


def install_gguf(
    spec: GGUFModelSpec,
    destination_dir: Path,
    *,
    archive: Path | None = None,
) -> Path:
    destination_dir.mkdir(parents=True, exist_ok=True)
    target = destination_dir / spec.filename

    if target.is_file():
        existing_hash, existing_size = _sha256_file(target)
        if existing_hash == spec.sha256 and existing_size == spec.size_bytes:
            _write_metadata(destination_dir, spec)
            return target

    fd, partial_raw = tempfile.mkstemp(prefix=f".{spec.filename}.", suffix=".partial", dir=destination_dir)
    os.close(fd)
    partial = Path(partial_raw)
    try:
        if archive is not None:
            shutil.copyfile(archive, partial)
            actual_hash, actual_size = _sha256_file(partial)
        else:
            actual_hash, actual_size = _download_to(spec.url, partial, spec.size_bytes)

        if actual_size != spec.size_bytes:
            raise ValueError(f"Model size mismatch: got {actual_size}, expected {spec.size_bytes}")
        if actual_hash != spec.sha256:
            raise ValueError(f"Model SHA-256 mismatch: got {actual_hash}, expected {spec.sha256}")

        os.chmod(partial, 0o644)
        os.replace(partial, target)
    except Exception:
        partial.unlink(missing_ok=True)
        raise

    _write_metadata(destination_dir, spec)
    return target


def _write_metadata(destination_dir: Path, spec: GGUFModelSpec) -> None:
    source_path = destination_dir / "SOURCE.json"
    source_path.write_text(
        json.dumps(
            {
                "model": "google/translategemma-4b-it",
                "quant": spec.quant,
                "repo": spec.repo,
                "filename": spec.filename,
                "sha256": spec.sha256,
                "size_bytes": spec.size_bytes,
                "license": spec.license,
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    os.chmod(source_path, 0o644)
    notice_path = destination_dir / "NOTICE"
    notice_path.write_text(
        NOTICE_TEXT.format(repo=spec.repo, filename=spec.filename, sha256=spec.sha256),
        encoding="utf-8",
    )
    os.chmod(notice_path, 0o644)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--quant",
        choices=sorted(TRANSLATEGEMMA_MODELS),
        default=DEFAULT_LLM_QUANT,
        help=f"GGUF quantization (default: {DEFAULT_LLM_QUANT})",
    )
    parser.add_argument("--archive", type=Path, help="Optional pre-downloaded local GGUF file")
    parser.add_argument(
        "--destination",
        type=Path,
        default=Path("/opt/gmed/mt-models-llm"),
        help="Target directory for the verified GGUF model",
    )
    args = parser.parse_args()
    spec = TRANSLATEGEMMA_MODELS[args.quant]
    installed = install_gguf(spec, args.destination, archive=args.archive)
    print(f"Installed TranslateGemma {spec.quant}: {installed} ({spec.size_bytes // (1024 * 1024)} MiB)")


if __name__ == "__main__":
    main()
