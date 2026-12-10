#!/usr/bin/env bash
# Download and verify the pinned TranslateGemma 4B IT GGUF model on a host.
#
# The machine-translation container has zero internet egress and mounts this
# folder read-only at /app/mt-models-llm. Run this script once on DEV or PROD
# (and again only if switching quantization between Q4_K_M and Q6_K).
#
# Usage:
#   PROD: sudo bash scripts/install-translategemma-model.sh --quant Q4_K_M --dir /opt/gmed/mt-models-llm
#   DEV:  bash scripts/install-translategemma-model.sh --quant Q4_K_M --dir /home/gmed/mt-models-llm
#   Offline archive: bash scripts/install-translategemma-model.sh --archive /path/to/file.gguf --dir /opt/gmed/mt-models-llm

set -euo pipefail

QUANT="Q4_K_M"
DEST_DIR="/opt/gmed/mt-models-llm"
ARCHIVE=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --quant)
      QUANT="${2:?missing value for --quant}"
      shift 2
      ;;
    --dir)
      DEST_DIR="${2:?missing value for --dir}"
      shift 2
      ;;
    --archive)
      ARCHIVE="${2:?missing value for --archive}"
      shift 2
      ;;
    -h|--help)
      sed -n '2,12p' "$0"
      exit 0
      ;;
    *)
      echo "ERROR: unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

REPO="mradermacher/translategemma-4b-it-GGUF"
REVISION="d37868f759d2f817a43d28dd80cf9f982ffa62fd"
case "$QUANT" in
  Q4_K_M)
    FILENAME="translategemma-4b-it.Q4_K_M.gguf"
    EXPECTED_SHA256="81200d03e843d2ec1ece6eeafe7d13cb6e5211e1fcd336ade55790b683a08330"
    EXPECTED_BYTES="2489909760"
    ;;
  Q6_K)
    FILENAME="translategemma-4b-it.Q6_K.gguf"
    EXPECTED_SHA256="9848d1c4c61020511d278e1a82d460f198d3214e19d74344ef09446cdc3cb544"
    EXPECTED_BYTES="3190755840"
    ;;
  *)
    echo "ERROR: unsupported --quant '$QUANT' (expected Q4_K_M or Q6_K)." >&2
    exit 1
    ;;
esac

URL="https://huggingface.co/${REPO}/resolve/${REVISION}/${FILENAME}"
TARGET="${DEST_DIR}/${FILENAME}"

mkdir -p "$DEST_DIR"
chmod 755 "$DEST_DIR"

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

size_of() {
  wc -c < "$1" | tr -dc '0-9'
}

write_metadata() {
  cat > "${DEST_DIR}/SOURCE.json" <<EOF
{
  "model": "google/translategemma-4b-it",
  "quant": "${QUANT}",
  "repo": "${REPO}",
  "filename": "${FILENAME}",
  "sha256": "${EXPECTED_SHA256}",
  "size_bytes": ${EXPECTED_BYTES},
  "license": "Gemma Terms of Use"
}
EOF
  cat > "${DEST_DIR}/NOTICE" <<EOF
TranslateGemma 4B IT (GGUF) — Offline Machine Translation Model
================================================================

Base model: Google TranslateGemma 4B IT (google/translategemma-4b-it)
GGUF package: ${REPO} (${FILENAME})
SHA-256: ${EXPECTED_SHA256}
License: Gemma Terms of Use (https://ai.google.dev/gemma/terms)

Gemma is provided under and subject to the Gemma Terms of Use found at
ai.google.dev/gemma/terms. Translations produced with this model are
unreviewed drafts and must be checked by a human before clinical use.
EOF
  chmod 644 "${DEST_DIR}/SOURCE.json" "${DEST_DIR}/NOTICE"
}

if [[ -f "$TARGET" ]]; then
  existing_size="$(size_of "$TARGET")"
  existing_hash="$(sha256_of "$TARGET")"
  if [[ "$existing_size" == "$EXPECTED_BYTES" && "$existing_hash" == "$EXPECTED_SHA256" ]]; then
    write_metadata
    echo "TranslateGemma ${QUANT} already installed and verified: ${TARGET}"
    exit 0
  fi
  echo "Existing file at ${TARGET} did not match pinned checksum; replacing."
fi

PARTIAL="$(mktemp "${DEST_DIR}/.${FILENAME}.XXXXXX.partial")"
cleanup() { rm -f "$PARTIAL"; }
trap cleanup EXIT

if [[ -n "$ARCHIVE" ]]; then
  echo "Copying local archive ${ARCHIVE}..."
  cp "$ARCHIVE" "$PARTIAL"
else
  echo "Downloading ${URL}..."
  curl --proto =https --tlsv1.2 --fail --show-error --location --retry 3 --retry-delay 5 \
    -o "$PARTIAL" "$URL"
fi

actual_size="$(size_of "$PARTIAL")"
if [[ "$actual_size" != "$EXPECTED_BYTES" ]]; then
  echo "ERROR: size mismatch for ${FILENAME}: got ${actual_size}, expected ${EXPECTED_BYTES}" >&2
  exit 1
fi

actual_hash="$(sha256_of "$PARTIAL")"
if [[ "$actual_hash" != "$EXPECTED_SHA256" ]]; then
  echo "ERROR: SHA-256 mismatch for ${FILENAME}: got ${actual_hash}, expected ${EXPECTED_SHA256}" >&2
  exit 1
fi

chmod 644 "$PARTIAL"
mv -f "$PARTIAL" "$TARGET"
trap - EXIT

write_metadata
echo "Installed and verified TranslateGemma ${QUANT}: ${TARGET}"
