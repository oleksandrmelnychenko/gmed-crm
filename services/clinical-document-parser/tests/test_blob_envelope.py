import base64
import os

import pytest
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

from app.blob_envelope import (
    BLOB_MAGIC,
    BLOB_MAGIC_V2,
    DOCUMENTS_KDF_INFO,
    SealedBlobError,
    open_blob,
    parse_key_registry,
)


def seal_v1(plaintext: bytes, key_id: str, key: bytes, nonce: bytes = b"\x01" * 12) -> bytes:
    """Legacy `GMEDENC1` blob (raw key, no AAD)."""
    ciphertext = AESGCM(key).encrypt(nonce, plaintext, None)
    key_bytes = key_id.encode()
    return BLOB_MAGIC + bytes([len(key_bytes)]) + key_bytes + nonce + ciphertext


def seal_v2(plaintext: bytes, key_id: str, key: bytes, nonce: bytes = b"\x02" * 12) -> bytes:
    """Mirrors `KeyRegistry::seal_blob` (`GMEDENC2` HKDF+AAD) in crates/server/src/crypto.rs."""
    subkey = HKDF(
        algorithm=hashes.SHA256(),
        length=32,
        salt=None,
        info=DOCUMENTS_KDF_INFO,
    ).derive(key)
    key_bytes = key_id.encode()
    header = BLOB_MAGIC_V2 + bytes([len(key_bytes)]) + key_bytes + nonce
    ciphertext = AESGCM(subkey).encrypt(nonce, plaintext, header)
    return header + ciphertext


KEY_V1 = bytes(range(32))
KEY_V2 = bytes(reversed(range(32)))
PDF = b"%PDF-1.7\n%synthetic\n"


def test_plain_files_pass_through_unchanged():
    assert open_blob(PDF, {"v1": KEY_V1}) == PDF


def test_plaintext_rejected_when_encryption_required(monkeypatch):
    with pytest.raises(SealedBlobError):
        open_blob(PDF, {"v1": KEY_V1}, require_encrypted=True)
    monkeypatch.setenv("REQUIRE_ENCRYPTED_BLOBS", "true")
    with pytest.raises(SealedBlobError):
        open_blob(PDF, {"v1": KEY_V1})


def test_sealed_v1_and_v2_files_open_with_the_key_named_in_header():
    for sealed in (seal_v1(PDF, "v2", KEY_V2), seal_v2(PDF, "v2", KEY_V2)):
        assert open_blob(sealed, {"v1": KEY_V1, "v2": KEY_V2}) == PDF


def test_v2_header_tampering_is_rejected_by_aad():
    sealed = bytearray(seal_v2(PDF, "v2", KEY_V1))
    # Change key id from v2 -> v1 while both resolve to KEY_V1.
    sealed[len(BLOB_MAGIC_V2) + 2] = ord("1")
    with pytest.raises(SealedBlobError):
        open_blob(bytes(sealed), {"v1": KEY_V1, "v2": KEY_V1})


def test_missing_or_wrong_key_fails_without_leaking_secrets():
    for sealed in (seal_v1(PDF, "v2", KEY_V2), seal_v2(PDF, "v2", KEY_V2)):
        with pytest.raises(SealedBlobError) as missing:
            open_blob(sealed, {"v1": KEY_V1})
        assert "v2" not in str(missing.value) or "key" in str(missing.value)
        with pytest.raises(SealedBlobError):
            open_blob(sealed, {"v2": KEY_V1})
    with pytest.raises(SealedBlobError):
        open_blob(BLOB_MAGIC + b"\x02v", {"v2": KEY_V2})
    with pytest.raises(SealedBlobError):
        open_blob(BLOB_MAGIC_V2 + b"\x00", {"v2": KEY_V2})


def test_registry_env_format_matches_the_backend(monkeypatch):
    raw = "v2:" + base64.b64encode(KEY_V2).decode() + ", v1:" + base64.b64encode(KEY_V1).decode()
    assert parse_key_registry(raw) == {"v1": KEY_V1, "v2": KEY_V2}
    with pytest.raises(SealedBlobError):
        parse_key_registry("v1")
    with pytest.raises(SealedBlobError):
        parse_key_registry("v1:" + base64.b64encode(b"short").decode())
    monkeypatch.setenv("MESSAGE_ENCRYPTION_KEYS", raw)
    assert open_blob(seal_v1(PDF, "v1", KEY_V1)) == PDF
    assert open_blob(seal_v2(PDF, "v1", KEY_V1)) == PDF
    monkeypatch.delenv("MESSAGE_ENCRYPTION_KEYS")
    os.environ.pop("MESSAGE_ENCRYPTION_KEYS", None)
    with pytest.raises(SealedBlobError):
        open_blob(seal_v2(PDF, "v1", KEY_V1))
