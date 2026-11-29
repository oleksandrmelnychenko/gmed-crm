"""Open uploaded document files sealed by the GMED backend.

The backend stores patient uploads encrypted at rest with the shared key
registry (`crates/server/src/crypto.rs`):
- Legacy v1 (`GMEDENC1`): 8-byte magic + 1-byte key-id length + key id +
  12-byte nonce + AES-256-GCM ciphertext under the raw master key (no AAD).
- Current v2 (`GMEDENC2`): 8-byte magic + 1-byte key-id length + key id +
  12-byte nonce + AES-256-GCM ciphertext under an HKDF-SHA256 subkey
  (`info = b"gmed-kdf-v1:documents"`) with the entire header+nonce bound as AAD.

Files without either magic pass through unchanged unless
``REQUIRE_ENCRYPTED_BLOBS`` is enabled. Any payload starting with ``GMEDENC1``
or ``GMEDENC2`` always fails closed on header corruption.
"""
from __future__ import annotations

import base64
import os

from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

BLOB_MAGIC = b"GMEDENC1"
BLOB_MAGIC_V1 = b"GMEDENC1"
BLOB_MAGIC_V2 = b"GMEDENC2"
DOCUMENTS_KDF_INFO = b"gmed-kdf-v1:documents"
NONCE_LEN = 12
KEY_LEN = 32


class SealedBlobError(ValueError):
    """The file is sealed (or plaintext is disallowed) and cannot be opened."""


def parse_key_registry(raw: str | None) -> dict[str, bytes]:
    """Parses ``id:base64,id:base64`` into a key map; malformed entries fail loudly."""
    keys: dict[str, bytes] = {}
    for entry in (raw or "").split(","):
        entry = entry.strip()
        if not entry:
            continue
        key_id, separator, encoded = entry.partition(":")
        key_id = key_id.strip()
        if not separator or not key_id:
            raise SealedBlobError("MESSAGE_ENCRYPTION_KEYS entry is not in id:base64 format")
        try:
            key = base64.b64decode(encoded.strip(), validate=True)
        except (ValueError, TypeError) as exc:
            raise SealedBlobError(f"key {key_id} is not valid base64") from exc
        if len(key) != KEY_LEN:
            raise SealedBlobError(f"key {key_id} must decode to {KEY_LEN} bytes")
        keys[key_id] = key
    return keys


def _registry() -> dict[str, bytes]:
    return parse_key_registry(os.environ.get("MESSAGE_ENCRYPTION_KEYS"))


def _require_encrypted_blobs() -> bool:
    raw = (os.environ.get("REQUIRE_ENCRYPTED_BLOBS") or "").strip().lower()
    return raw in {"1", "true", "yes", "on"}


def _derive_documents_subkey(master_key: bytes) -> bytes:
    return HKDF(
        algorithm=hashes.SHA256(),
        length=KEY_LEN,
        salt=None,
        info=DOCUMENTS_KDF_INFO,
    ).derive(master_key)


def is_sealed(data: bytes) -> bool:
    return data.startswith(BLOB_MAGIC_V2) or data.startswith(BLOB_MAGIC_V1)


def open_blob(
    data: bytes,
    keys: dict[str, bytes] | None = None,
    *,
    require_encrypted: bool | None = None,
) -> bytes:
    """Returns the plaintext of a sealed file, or the bytes unchanged when plain."""
    if data.startswith(BLOB_MAGIC_V2):
        version = 2
        magic_len = len(BLOB_MAGIC_V2)
    elif data.startswith(BLOB_MAGIC_V1):
        version = 1
        magic_len = len(BLOB_MAGIC_V1)
    else:
        enforce = _require_encrypted_blobs() if require_encrypted is None else require_encrypted
        if enforce:
            raise SealedBlobError("unencrypted document blobs are disallowed")
        return data

    body = data[magic_len:]
    if not body:
        raise SealedBlobError("sealed document header is truncated")
    id_len = body[0]
    if id_len == 0:
        raise SealedBlobError("sealed document key id is empty")
    key_id_bytes = body[1 : 1 + id_len]
    if len(key_id_bytes) != id_len:
        raise SealedBlobError("sealed document header is truncated")
    try:
        key_id = key_id_bytes.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise SealedBlobError("sealed document key id is invalid") from exc
    rest = body[1 + id_len :]
    if len(rest) < NONCE_LEN:
        raise SealedBlobError("sealed document nonce is missing")
    nonce, ciphertext = rest[:NONCE_LEN], rest[NONCE_LEN:]
    registry = keys if keys is not None else _registry()
    key = registry.get(key_id)
    if key is None:
        raise SealedBlobError(
            "sealed document uses a key the parser does not have; "
            "set MESSAGE_ENCRYPTION_KEYS to the backend's registry"
        )
    try:
        if version == 2:
            subkey = _derive_documents_subkey(key)
            aad = data[: magic_len + 1 + id_len + NONCE_LEN]
            return AESGCM(subkey).decrypt(nonce, ciphertext, aad)
        return AESGCM(key).decrypt(nonce, ciphertext, None)
    except InvalidTag as exc:
        raise SealedBlobError("sealed document failed authentication") from exc
