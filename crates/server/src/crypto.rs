//! AES-256-GCM encryption with HKDF-SHA256 domain separation, AAD binding,
//! and named-key rotation support.
//!
//! Operational model:
//! - A `KeyRegistry` holds many master keys, each with a short string id (`v1`,
//!   `v2`, `legacy`). One id is marked "active" and used for all new encryption.
//! - Each storage domain (`Domain`) derives an independent 256-bit subkey via
//!   HKDF-SHA256 (`info = "gmed-kdf-v1:<domain>"`), so compromising or misusing
//!   one domain's ciphertexts cannot cross-decrypt another domain.
//! - Versioned database ciphertexts start with the 4-byte prefix `GA2\0` and
//!   authenticate caller-supplied AAD (typically `table:row_id[:column]`) under
//!   the domain subkey, preventing row-to-row or cross-table transplantation.
//!   Legacy ciphertexts without `GA2\0` continue to decrypt under the raw master
//!   key until the key rotation sweep upgrades them.
//! - Uploaded document blobs use the `GMEDENC2` envelope (`GMEDENC2` + 1-byte
//!   key-id length + key id + 12-byte nonce + AES-256-GCM ciphertext under the
//!   `documents` HKDF subkey with the entire header+nonce bound as AAD). Legacy
//!   `GMEDENC1` blobs remain readable and are upgraded by the document rewrap
//!   sweep.
//!
//! Env format (all base64-encoded 32-byte keys):
//! ```text
//! MESSAGE_ENCRYPTION_KEYS=v2:BASE64KEY,v1:BASE64KEY
//! MESSAGE_ENCRYPTION_KEY_ACTIVE=v2          # optional, defaults to first
//! MESSAGE_ENCRYPTION_KEY=BASE64KEY          # legacy single-key fallback
//! ```

use std::collections::HashMap;

use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, Generate, KeyInit, Payload},
};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub const NONCE_LEN: usize = 12;

/// Id used for rows that were encrypted before the registry existed.
pub const LEGACY_KEY_ID: &str = "legacy";

/// Prefix for HKDF-domain-separated, AAD-bound database ciphertexts.
const V2_CIPHERTEXT_PREFIX: &[u8; 4] = b"GA2\0";

/// SHA-256 hex digest of the decoded 32-byte key committed in `.env.dev`.
/// Never allowed on non-local environments.
const COMMITTED_DEV_KEY_SHA256: &str =
    "b5e7d2274a0ea91f922f78ffcb990d897b27dffea0954551b05ea20c4a09cd4c";

/// Cryptographic key-separation domains derived from each master key via
/// HKDF-SHA256. Keep every `kdf_info()` string immutable once deployed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Domain {
    DirectMessages,
    ChatAttachments,
    Documents,
    Totp,
    MailCredentials,
    SignatureCredentials,
    MollieCredentials,
    DatevCredentials,
    DatevOauthPending,
    InternalNoteAttachments,
    InternalNotes,
    ConciergeTaskAttachments,
    NotificationChannels,
    LoginThrottle,
    AuditIpSalt,
}

impl Domain {
    pub const fn kdf_info(self) -> &'static [u8] {
        match self {
            Domain::DirectMessages => b"gmed-kdf-v1:direct_messages",
            Domain::ChatAttachments => b"gmed-kdf-v1:chat_attachments",
            Domain::Documents => b"gmed-kdf-v1:documents",
            Domain::Totp => b"gmed-kdf-v1:totp",
            Domain::MailCredentials => b"gmed-kdf-v1:mail_credentials",
            Domain::SignatureCredentials => b"gmed-kdf-v1:signature_credentials",
            Domain::MollieCredentials => b"gmed-kdf-v1:mollie_credentials",
            Domain::DatevCredentials => b"gmed-kdf-v1:datev_credentials",
            Domain::DatevOauthPending => b"gmed-kdf-v1:datev_oauth_pending",
            Domain::InternalNoteAttachments => b"gmed-kdf-v1:internal_note_attachments",
            Domain::InternalNotes => b"gmed-kdf-v1:internal_notes",
            Domain::ConciergeTaskAttachments => b"gmed-kdf-v1:concierge_task_attachments",
            Domain::NotificationChannels => b"gmed-kdf-v1:notification_channels",
            Domain::LoginThrottle => b"gmed-kdf-v1:login_throttle",
            Domain::AuditIpSalt => b"gmed-kdf-v1:audit_ip_salt",
        }
    }
}

/// Derives a 32-byte key from `ikm` using HKDF-SHA256 with the given context `info`.
pub fn derive_hkdf_sha256(ikm: &[u8], info: &[u8]) -> Zeroizing<[u8; 32]> {
    let hk = Hkdf::<Sha256>::new(None, ikm);
    let mut out = Zeroizing::new([0u8; 32]);
    hk.expand(info, &mut *out)
        .expect("32-byte HKDF-SHA256 output is always valid");
    out
}

/// Returns `true` if `ciphertext` uses the v2 HKDF+AAD envelope (`GA2\0`).
pub fn is_v2_ciphertext(ciphertext: &[u8]) -> bool {
    ciphertext.starts_with(V2_CIPHERTEXT_PREFIX)
}

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("encryption failed")]
    Encrypt,
    #[error("decryption failed")]
    Decrypt,
    #[error("nonce must be {NONCE_LEN} bytes")]
    BadNonce,
    #[error("unknown encryption key id: {0}")]
    UnknownKeyId(String),
    #[error("decrypted payload is not valid UTF-8")]
    InvalidUtf8,
    #[error("malformed sealed blob header")]
    MalformedBlob,
    #[error("unencrypted document blobs are disallowed")]
    PlaintextBlobRejected,
}

#[derive(Debug, thiserror::Error)]
pub enum KeyRegistryError {
    #[error("MESSAGE_ENCRYPTION_KEYS is empty")]
    Empty,
    /// The 1-based position of the entry: the entry itself may be a bare key
    /// and never goes into the error (security review F-141).
    #[error("entry #{0} is not in `id:base64` format")]
    BadEntry(usize),
    #[error("invalid key id: {0}")]
    BadKeyId(String),
    #[error("key {0} is not valid base64: {1}")]
    BadBase64(String, String),
    #[error("key {0} must decode to exactly 32 bytes, got {1}")]
    BadLength(String, usize),
    #[error("key {0} is weak (all-zero or low-entropy material)")]
    WeakKey(String),
    #[error("active key id `{0}` is not present in the registry")]
    UnknownActive(String),
    #[error("duplicate key id: {0}")]
    Duplicate(String),
}

fn is_valid_key_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 255
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

#[derive(Clone)]
struct KeyEntry {
    raw_key: Zeroizing<[u8; 32]>,
    legacy_cipher: Aes256Gcm,
}

impl KeyEntry {
    fn new(key: [u8; 32]) -> Self {
        let raw_key = Zeroizing::new(key);
        let legacy_cipher = Aes256Gcm::new((&*raw_key).into());
        Self {
            raw_key,
            legacy_cipher,
        }
    }

    fn derive_cipher(&self, domain: Domain) -> Aes256Gcm {
        let subkey = derive_hkdf_sha256(&*self.raw_key, domain.kdf_info());
        Aes256Gcm::new((&*subkey).into())
    }
}

pub struct KeyRegistry {
    entries: HashMap<String, KeyEntry>,
    active: String,
}

impl KeyRegistry {
    /// Builds a registry from `(id, raw_key_bytes)` pairs.
    pub fn from_pairs(
        pairs: Vec<(String, [u8; 32])>,
        active: String,
    ) -> Result<Self, KeyRegistryError> {
        if pairs.is_empty() {
            return Err(KeyRegistryError::Empty);
        }
        let mut entries = HashMap::new();
        for (id, key) in pairs {
            if !is_valid_key_id(&id) {
                return Err(KeyRegistryError::BadKeyId(id));
            }
            if entries.contains_key(&id) {
                return Err(KeyRegistryError::Duplicate(id));
            }
            entries.insert(id, KeyEntry::new(key));
        }
        if !entries.contains_key(&active) {
            return Err(KeyRegistryError::UnknownActive(active));
        }
        Ok(Self { entries, active })
    }

    /// Builds a registry by reading env vars. See module docs for format.
    pub fn from_env() -> Result<Self, KeyRegistryError> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};

        let mut pairs: Vec<(String, [u8; 32])> = Vec::new();
        let mut first_id: Option<String> = None;

        if let Ok(multi) = std::env::var("MESSAGE_ENCRYPTION_KEYS") {
            for (position, entry) in multi
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .enumerate()
            {
                let (id, b64) = entry
                    .split_once(':')
                    .ok_or(KeyRegistryError::BadEntry(position + 1))?;
                let id = id.trim().to_string();
                if !is_valid_key_id(&id) {
                    return Err(KeyRegistryError::BadKeyId(id));
                }
                let bytes = Zeroizing::new(
                    STANDARD
                        .decode(b64.trim())
                        .map_err(|e| KeyRegistryError::BadBase64(id.clone(), e.to_string()))?,
                );
                if bytes.len() != 32 {
                    return Err(KeyRegistryError::BadLength(id, bytes.len()));
                }
                let mut key = Zeroizing::new([0u8; 32]);
                key.copy_from_slice(&bytes);
                if *key == [0u8; 32] {
                    return Err(KeyRegistryError::WeakKey(id));
                }
                if first_id.is_none() {
                    first_id = Some(id.clone());
                }
                pairs.push((id, *key));
            }
        }

        // Backward-compat: bare MESSAGE_ENCRYPTION_KEY counts as the legacy id.
        if let Ok(legacy) = std::env::var("MESSAGE_ENCRYPTION_KEY")
            && !legacy.trim().is_empty()
        {
            let bytes = Zeroizing::new(STANDARD.decode(legacy.trim()).map_err(|e| {
                KeyRegistryError::BadBase64(LEGACY_KEY_ID.to_string(), e.to_string())
            })?);
            if bytes.len() != 32 {
                return Err(KeyRegistryError::BadLength(
                    LEGACY_KEY_ID.to_string(),
                    bytes.len(),
                ));
            }
            let mut key = Zeroizing::new([0u8; 32]);
            key.copy_from_slice(&bytes);
            if *key == [0u8; 32] {
                return Err(KeyRegistryError::WeakKey(LEGACY_KEY_ID.to_string()));
            }
            // Only insert legacy if it isn't already in MESSAGE_ENCRYPTION_KEYS.
            if !pairs.iter().any(|(id, _)| id == LEGACY_KEY_ID) {
                pairs.push((LEGACY_KEY_ID.to_string(), *key));
                if first_id.is_none() {
                    first_id = Some(LEGACY_KEY_ID.to_string());
                }
            }
        }

        let active = std::env::var("MESSAGE_ENCRYPTION_KEY_ACTIVE")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or(first_id)
            .ok_or(KeyRegistryError::Empty)?;

        Self::from_pairs(pairs, active)
    }

    /// Refuses weak, constant-byte, or committed `.env.dev` keys on hosted/production
    /// deployments.
    pub fn validate_for_hosted_environment(&self) -> Result<(), String> {
        for (id, entry) in &self.entries {
            let bytes = &*entry.raw_key;
            if bytes.iter().all(|&b| b == bytes[0]) {
                return Err(format!(
                    "encryption key `{id}` has constant-byte material and cannot be used in a hosted environment"
                ));
            }
            let digest = hex::encode(Sha256::digest(bytes));
            if digest == COMMITTED_DEV_KEY_SHA256 {
                return Err(format!(
                    "encryption key `{id}` matches the committed .env.dev key — rotate immediately"
                ));
            }
        }
        Ok(())
    }

    /// Returns the id new ciphertexts should be sealed with.
    pub fn active_id(&self) -> &str {
        &self.active
    }

    /// Returns true if the given key id is the active one.
    pub fn is_active(&self, id: &str) -> bool {
        id == self.active
    }

    /// All known ids, useful for status reporting.
    pub fn known_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.entries.keys().cloned().collect();
        ids.sort();
        ids
    }

    fn entry(&self, id: &str) -> Result<&KeyEntry, CryptoError> {
        self.entries
            .get(id)
            .ok_or_else(|| CryptoError::UnknownKeyId(id.to_string()))
    }

    /// Encrypts `plaintext` with an HKDF-derived subkey for `domain` and binds
    /// `aad` into the GCM authentication tag (`GA2\0` envelope).
    pub fn encrypt_aad(
        &self,
        domain: Domain,
        aad: &[u8],
        plaintext: &[u8],
    ) -> Result<(Vec<u8>, Vec<u8>, String), CryptoError> {
        let cipher = self.entry(&self.active)?.derive_cipher(domain);
        let nonce = Nonce::generate();
        let ct = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad,
                },
            )
            .map_err(|_| CryptoError::Encrypt)?;
        let mut out = Vec::with_capacity(V2_CIPHERTEXT_PREFIX.len() + ct.len());
        out.extend_from_slice(V2_CIPHERTEXT_PREFIX);
        out.extend_from_slice(&ct);
        Ok((out, nonce.to_vec(), self.active.clone()))
    }

    pub fn encrypt_str_aad(
        &self,
        domain: Domain,
        aad: &[u8],
        plaintext: &str,
    ) -> Result<(Vec<u8>, Vec<u8>, String), CryptoError> {
        self.encrypt_aad(domain, aad, plaintext.as_bytes())
    }

    /// Decrypts a ciphertext that may be either a v2 HKDF+AAD envelope (`GA2\0`)
    /// or a legacy unscoped ciphertext sealed before domain separation existed.
    /// A `GA2\0` payload NEVER falls back to legacy decryption.
    pub fn decrypt_aad(
        &self,
        key_id: &str,
        domain: Domain,
        aad: &[u8],
        ciphertext: &[u8],
        nonce: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        if nonce.len() != NONCE_LEN {
            return Err(CryptoError::BadNonce);
        }
        let entry = self.entry(key_id)?;
        let nonce = Nonce::try_from(nonce).map_err(|_| CryptoError::BadNonce)?;
        if let Some(v2_ct) = ciphertext.strip_prefix(V2_CIPHERTEXT_PREFIX) {
            let cipher = entry.derive_cipher(domain);
            cipher
                .decrypt(&nonce, Payload { msg: v2_ct, aad })
                .map_err(|_| CryptoError::Decrypt)
        } else {
            entry
                .legacy_cipher
                .decrypt(&nonce, ciphertext)
                .map_err(|_| CryptoError::Decrypt)
        }
    }

    /// Same as [`Self::decrypt_aad`], returning a buffer that zeroes itself on drop.
    pub fn decrypt_aad_zeroizing(
        &self,
        key_id: &str,
        domain: Domain,
        aad: &[u8],
        ciphertext: &[u8],
        nonce: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
        self.decrypt_aad(key_id, domain, aad, ciphertext, nonce)
            .map(Zeroizing::new)
    }

    /// Decrypts a UTF-8 string using domain-separated HKDF+AAD (or legacy format).
    /// Fails closed on invalid UTF-8 instead of silently replacing bytes.
    pub fn decrypt_to_string_aad(
        &self,
        key_id: &str,
        domain: Domain,
        aad: &[u8],
        ciphertext: &[u8],
        nonce: &[u8],
    ) -> Result<String, CryptoError> {
        let bytes = self.decrypt_aad(key_id, domain, aad, ciphertext, nonce)?;
        String::from_utf8(bytes).map_err(|_| CryptoError::InvalidUtf8)
    }

    /// Legacy unscoped encryption retained for backward compatibility with
    /// older callers and tests; prefer [`Self::encrypt_aad`].
    pub fn encrypt(&self, plaintext: &[u8]) -> Result<(Vec<u8>, Vec<u8>, String), CryptoError> {
        let cipher = &self.entry(&self.active)?.legacy_cipher;
        let nonce = Nonce::generate();
        let ct = cipher
            .encrypt(&nonce, plaintext)
            .map_err(|_| CryptoError::Encrypt)?;
        Ok((ct, nonce.to_vec(), self.active.clone()))
    }

    pub fn encrypt_str(&self, plaintext: &str) -> Result<(Vec<u8>, Vec<u8>, String), CryptoError> {
        self.encrypt(plaintext.as_bytes())
    }

    /// Decrypts a legacy unscoped ciphertext using the key id stored alongside it.
    pub fn decrypt(
        &self,
        key_id: &str,
        ciphertext: &[u8],
        nonce: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        if nonce.len() != NONCE_LEN {
            return Err(CryptoError::BadNonce);
        }
        let cipher = &self.entry(key_id)?.legacy_cipher;
        let nonce = Nonce::try_from(nonce).map_err(|_| CryptoError::BadNonce)?;
        cipher
            .decrypt(&nonce, ciphertext)
            .map_err(|_| CryptoError::Decrypt)
    }

    pub fn decrypt_to_string(
        &self,
        key_id: &str,
        ciphertext: &[u8],
        nonce: &[u8],
    ) -> Result<String, CryptoError> {
        let bytes = self.decrypt(key_id, ciphertext, nonce)?;
        String::from_utf8(bytes).map_err(|_| CryptoError::InvalidUtf8)
    }
}

// ---------------------------------------------------------------------------
// Document blobs at rest
//
// Uploaded files share the key registry without adding DB columns:
// - Legacy v1: `GMEDENC1` + 1-byte key-id len + key id + 12-byte nonce + ct
//   (raw key, empty AAD).
// - Current v2: `GMEDENC2` + 1-byte key-id len + key id + 12-byte nonce + ct
//   (HKDF-SHA256 `gmed-kdf-v1:documents` subkey, AAD = full header + nonce).
// Any buffer starting with `GMEDENC1` or `GMEDENC2` ALWAYS fails closed on
// malformed/truncated headers instead of falling back to plaintext.
// ---------------------------------------------------------------------------

pub const BLOB_MAGIC_V1: &[u8; 8] = b"GMEDENC1";
pub const BLOB_MAGIC_V2: &[u8; 8] = b"GMEDENC2";

static SHARED_REGISTRY: std::sync::OnceLock<std::sync::Arc<KeyRegistry>> =
    std::sync::OnceLock::new();

/// Makes the registry reachable from code paths that only see file names, such
/// as the document storage helpers. The first installed registry wins.
pub fn install_shared_registry(registry: std::sync::Arc<KeyRegistry>) {
    let _ = SHARED_REGISTRY.set(registry);
}

pub fn shared_registry() -> Option<std::sync::Arc<KeyRegistry>> {
    SHARED_REGISTRY.get().cloned()
}

/// Whether unencrypted legacy blobs should be refused on read (`REQUIRE_ENCRYPTED_BLOBS=true`).
pub fn require_encrypted_blobs() -> bool {
    std::env::var("REQUIRE_ENCRYPTED_BLOBS")
        .ok()
        .is_some_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
}

/// Returns `true` if `bytes` begins with a sealed-blob magic (`GMEDENC1` or `GMEDENC2`),
/// even if the remainder of the header is truncated or corrupt.
pub fn is_sealed_blob_prefix(bytes: &[u8]) -> bool {
    bytes.starts_with(BLOB_MAGIC_V2) || bytes.starts_with(BLOB_MAGIC_V1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlobState {
    Plaintext,
    /// Legacy `GMEDENC1` format without HKDF/AAD — needs rewrap to `GMEDENC2`.
    LegacyV1 {
        active_key: bool,
    },
    /// Current `GMEDENC2` format with HKDF + header-authenticated AAD.
    Sealed {
        active_key: bool,
    },
    /// Begins with a sealed magic prefix but has a truncated or corrupt header.
    Malformed,
}

fn parse_blob_header(bytes: &[u8]) -> Result<Option<(u8, &str, usize)>, CryptoError> {
    let version = if bytes.starts_with(BLOB_MAGIC_V2) {
        2u8
    } else if bytes.starts_with(BLOB_MAGIC_V1) {
        1u8
    } else {
        return Ok(None);
    };
    let rest = &bytes[8..];
    let (&len_byte, rest) = rest.split_first().ok_or(CryptoError::MalformedBlob)?;
    let id_len = usize::from(len_byte);
    if id_len == 0 {
        return Err(CryptoError::MalformedBlob);
    }
    let id_bytes = rest.get(..id_len).ok_or(CryptoError::MalformedBlob)?;
    let key_id = std::str::from_utf8(id_bytes).map_err(|_| CryptoError::MalformedBlob)?;
    if !is_valid_key_id(key_id) {
        return Err(CryptoError::MalformedBlob);
    }
    let body_offset = 8 + 1 + id_len;
    Ok(Some((version, key_id, body_offset)))
}

pub fn blob_key_id(bytes: &[u8]) -> Option<&str> {
    match parse_blob_header(bytes) {
        Ok(Some((_, key_id, _))) => Some(key_id),
        _ => None,
    }
}

impl KeyRegistry {
    pub fn blob_state(&self, bytes: &[u8]) -> BlobState {
        match parse_blob_header(bytes) {
            Ok(Some((2, id, _))) => BlobState::Sealed {
                active_key: self.is_active(id),
            },
            Ok(Some((1, id, _))) => BlobState::LegacyV1 {
                active_key: self.is_active(id),
            },
            Ok(Some((_, _, _))) => BlobState::Malformed,
            Ok(None) => BlobState::Plaintext,
            Err(_) => BlobState::Malformed,
        }
    }

    /// Seals `plaintext` in the authenticated `GMEDENC2` envelope using the
    /// `Domain::Documents` HKDF subkey and binding `magic || key_id_len || key_id || nonce`
    /// as AES-256-GCM AAD.
    pub fn seal_blob(&self, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let entry = self.entry(&self.active)?;
        let cipher = entry.derive_cipher(Domain::Documents);
        let key_id = self.active.as_bytes();
        let key_id_len = u8::try_from(key_id.len()).map_err(|_| CryptoError::Encrypt)?;
        let nonce = Nonce::generate();

        let header_len = BLOB_MAGIC_V2.len() + 1 + key_id.len() + NONCE_LEN;
        let mut header = Vec::with_capacity(header_len);
        header.extend_from_slice(BLOB_MAGIC_V2);
        header.push(key_id_len);
        header.extend_from_slice(key_id);
        header.extend_from_slice(&nonce);

        let ciphertext = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad: &header,
                },
            )
            .map_err(|_| CryptoError::Encrypt)?;

        let mut out = Vec::with_capacity(header.len() + ciphertext.len());
        out.extend_from_slice(&header);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Returns the plaintext of a `GMEDENC2` or legacy `GMEDENC1` blob, or the
    /// bytes unchanged when the file predates encryption (unless
    /// `REQUIRE_ENCRYPTED_BLOBS` is enabled). Any buffer starting with a sealed
    /// magic always fails closed on header corruption.
    pub fn open_blob(&self, bytes: &[u8]) -> Result<Vec<u8>, CryptoError> {
        self.open_blob_with_policy(bytes, require_encrypted_blobs())
    }

    pub fn open_blob_with_policy(
        &self,
        bytes: &[u8],
        reject_plaintext: bool,
    ) -> Result<Vec<u8>, CryptoError> {
        let Some((version, key_id, body_offset)) = parse_blob_header(bytes)? else {
            if reject_plaintext {
                return Err(CryptoError::PlaintextBlobRejected);
            }
            return Ok(bytes.to_vec());
        };
        let body = &bytes[body_offset..];
        if body.len() < NONCE_LEN {
            return Err(CryptoError::BadNonce);
        }
        let (nonce, ciphertext) = body.split_at(NONCE_LEN);
        match version {
            2 => {
                let entry = self.entry(key_id)?;
                let cipher = entry.derive_cipher(Domain::Documents);
                let aad = &bytes[..body_offset + NONCE_LEN];
                let nonce = Nonce::try_from(nonce).map_err(|_| CryptoError::BadNonce)?;
                cipher
                    .decrypt(
                        &nonce,
                        Payload {
                            msg: ciphertext,
                            aad,
                        },
                    )
                    .map_err(|_| CryptoError::Decrypt)
            }
            1 => self.decrypt(key_id, ciphertext, nonce),
            _ => Err(CryptoError::MalformedBlob),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry_with(active: &str, pairs: &[(&str, [u8; 32])]) -> KeyRegistry {
        KeyRegistry::from_pairs(
            pairs
                .iter()
                .map(|(id, key)| ((*id).to_string(), *key))
                .collect(),
            active.to_string(),
        )
        .unwrap()
    }

    #[test]
    fn roundtrip_active_key() {
        let reg = registry_with("v1", &[("v1", [7u8; 32])]);
        let (ct, nonce, key_id) = reg.encrypt_str("hello світ").unwrap();
        assert_eq!(key_id, "v1");
        let pt = reg.decrypt_to_string(&key_id, &ct, &nonce).unwrap();
        assert_eq!(pt, "hello світ");
    }

    #[test]
    fn roundtrip_hkdf_aad_blocks_cross_domain_and_cross_row_transplantation() {
        let reg = registry_with("v1", &[("v1", [7u8; 32])]);
        let (ct, nonce, key_id) = reg
            .encrypt_str_aad(Domain::Totp, b"user_totp:alice", "JBSWY3DPEHPK3PXP")
            .unwrap();
        assert!(is_v2_ciphertext(&ct));
        assert_eq!(
            reg.decrypt_to_string_aad(&key_id, Domain::Totp, b"user_totp:alice", &ct, &nonce)
                .unwrap(),
            "JBSWY3DPEHPK3PXP"
        );
        // Transplanting to another user's row (wrong AAD) must fail.
        assert!(
            reg.decrypt_to_string_aad(&key_id, Domain::Totp, b"user_totp:bob", &ct, &nonce)
                .is_err()
        );
        // Transplanting to another cryptographic domain must fail.
        assert!(
            reg.decrypt_to_string_aad(
                &key_id,
                Domain::DirectMessages,
                b"user_totp:alice",
                &ct,
                &nonce
            )
            .is_err()
        );
    }

    #[test]
    fn legacy_ciphertext_decrypts_via_decrypt_aad_and_invalid_utf8_fails_closed() {
        let reg = registry_with("v1", &[("v1", [7u8; 32])]);
        let (ct, nonce, key_id) = reg.encrypt_str("legacy row").unwrap();
        assert!(!is_v2_ciphertext(&ct));
        assert_eq!(
            reg.decrypt_to_string_aad(&key_id, Domain::DirectMessages, b"row:1", &ct, &nonce)
                .unwrap(),
            "legacy row"
        );

        let (bad_ct, bad_nonce, bad_key) = reg
            .encrypt_aad(Domain::DirectMessages, b"row:2", &[0xFF, 0xFE, 0xFD])
            .unwrap();
        assert!(matches!(
            reg.decrypt_to_string_aad(
                &bad_key,
                Domain::DirectMessages,
                b"row:2",
                &bad_ct,
                &bad_nonce
            ),
            Err(CryptoError::InvalidUtf8)
        ));
    }

    #[test]
    fn rotation_preserves_old_reads() {
        let reg_v1 = registry_with("v1", &[("v1", [7u8; 32])]);
        let (ct, nonce, key_id) = reg_v1.encrypt_str("yesterday").unwrap();

        let reg_v2 = registry_with("v2", &[("v2", [9u8; 32]), ("v1", [7u8; 32])]);
        let (_, _, new_id) = reg_v2.encrypt_str("today").unwrap();
        assert_eq!(new_id, "v2");
        let pt = reg_v2.decrypt_to_string(&key_id, &ct, &nonce).unwrap();
        assert_eq!(pt, "yesterday");
    }

    #[test]
    fn unknown_key_id_fails() {
        let reg = registry_with("v1", &[("v1", [7u8; 32])]);
        let (ct, nonce, _) = reg.encrypt_str("x").unwrap();
        let result = reg.decrypt("v999", &ct, &nonce);
        assert!(matches!(result, Err(CryptoError::UnknownKeyId(_))));
    }

    #[test]
    fn cross_key_decrypt_fails() {
        let reg = registry_with("v2", &[("v1", [7u8; 32]), ("v2", [9u8; 32])]);
        let (ct, nonce, _) = reg.encrypt_str("secret").unwrap();
        assert!(reg.decrypt("v1", &ct, &nonce).is_err());
    }

    #[test]
    fn tamper_fails() {
        let reg = registry_with("v1", &[("v1", [7u8; 32])]);
        let (mut ct, nonce, key_id) = reg.encrypt_str("authentic").unwrap();
        ct[0] ^= 0xFF;
        assert!(reg.decrypt(&key_id, &ct, &nonce).is_err());
    }

    #[test]
    fn wrong_nonce_fails() {
        let reg = registry_with("v1", &[("v1", [7u8; 32])]);
        let (ct, _, key_id) = reg.encrypt_str("x").unwrap();
        let bad = [0u8; NONCE_LEN];
        assert!(reg.decrypt(&key_id, &ct, &bad).is_err());
    }

    #[test]
    fn different_nonces_each_call() {
        let reg = registry_with("v1", &[("v1", [7u8; 32])]);
        let (_, n1, _) = reg.encrypt_str("same text").unwrap();
        let (_, n2, _) = reg.encrypt_str("same text").unwrap();
        assert_ne!(n1, n2);
    }

    #[test]
    fn empty_registry_rejected() {
        let result = KeyRegistry::from_pairs(Vec::new(), "v1".into());
        assert!(matches!(result, Err(KeyRegistryError::Empty)));
    }

    #[test]
    fn unknown_active_rejected() {
        let result = KeyRegistry::from_pairs(vec![("v1".into(), [0u8; 32])], "v999".into());
        assert!(matches!(result, Err(KeyRegistryError::UnknownActive(_))));
    }

    #[test]
    fn duplicate_id_rejected() {
        let result = KeyRegistry::from_pairs(
            vec![("v1".into(), [0u8; 32]), ("v1".into(), [1u8; 32])],
            "v1".into(),
        );
        assert!(matches!(result, Err(KeyRegistryError::Duplicate(_))));
    }

    #[test]
    fn hosted_validation_rejects_weak_constant_keys() {
        let weak = registry_with("v1", &[("v1", [0u8; 32])]);
        assert!(weak.validate_for_hosted_environment().is_err());
        let mut strong = [0u8; 32];
        for (idx, byte) in strong.iter_mut().enumerate() {
            *byte = (idx as u8).wrapping_mul(37).wrapping_add(11);
        }
        let ok = registry_with("v1", &[("v1", strong)]);
        assert!(ok.validate_for_hosted_environment().is_ok());
    }
}

#[cfg(test)]
mod blob_tests {
    use super::*;

    fn registry() -> KeyRegistry {
        KeyRegistry::from_pairs(
            vec![("v1".to_string(), [7u8; 32]), ("v2".to_string(), [9u8; 32])],
            "v2".to_string(),
        )
        .unwrap()
    }

    fn seal_legacy_v1(reg: &KeyRegistry, plaintext: &[u8]) -> Vec<u8> {
        let (ct, nonce, key_id) = reg.encrypt(plaintext).unwrap();
        let mut out = Vec::new();
        out.extend_from_slice(BLOB_MAGIC_V1);
        out.push(key_id.len() as u8);
        out.extend_from_slice(key_id.as_bytes());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        out
    }

    #[test]
    fn sealed_blob_round_trips_and_names_its_key() {
        let registry = registry();
        let sealed = registry.seal_blob(b"%PDF-1.7 patient file").unwrap();
        assert!(sealed.starts_with(BLOB_MAGIC_V2));
        assert_eq!(blob_key_id(&sealed), Some("v2"));
        assert_eq!(
            registry.blob_state(&sealed),
            BlobState::Sealed { active_key: true }
        );
        assert_eq!(
            registry.open_blob(&sealed).unwrap(),
            b"%PDF-1.7 patient file"
        );
    }

    #[test]
    fn legacy_v1_blob_still_opens_and_reports_legacy_state() {
        let old =
            KeyRegistry::from_pairs(vec![("v1".to_string(), [7u8; 32])], "v1".to_string()).unwrap();
        let legacy = seal_legacy_v1(&old, b"legacy scan");
        let registry = registry();
        assert_eq!(
            registry.blob_state(&legacy),
            BlobState::LegacyV1 { active_key: false }
        );
        assert_eq!(registry.open_blob(&legacy).unwrap(), b"legacy scan");
    }

    #[test]
    fn truncated_sealed_blob_fails_closed_instead_of_returning_plaintext() {
        let registry = registry();
        let truncated = b"GMEDENC2\x05v2";
        assert!(is_sealed_blob_prefix(truncated));
        assert_eq!(registry.blob_state(truncated), BlobState::Malformed);
        assert!(matches!(
            registry.open_blob(truncated),
            Err(CryptoError::MalformedBlob)
        ));
    }

    #[test]
    fn header_tampering_on_v2_blob_is_rejected_by_aad() {
        let same_key = KeyRegistry::from_pairs(
            vec![("v1".to_string(), [7u8; 32]), ("v2".to_string(), [7u8; 32])],
            "v2".to_string(),
        )
        .unwrap();
        let mut sealed = same_key.seal_blob(b"sensitive").unwrap();
        // Flip key id byte from '2' to '1' even though both map to the same key bytes.
        let idx = BLOB_MAGIC_V2.len() + 2;
        sealed[idx] = b'1';
        assert!(same_key.open_blob(&sealed).is_err());
    }

    #[test]
    fn plaintext_blob_respects_policy() {
        let registry = registry();
        assert_eq!(registry.blob_state(b"%PDF-1.7"), BlobState::Plaintext);
        assert_eq!(
            registry.open_blob_with_policy(b"%PDF-1.7", false).unwrap(),
            b"%PDF-1.7"
        );
        assert!(matches!(
            registry.open_blob_with_policy(b"%PDF-1.7", true),
            Err(CryptoError::PlaintextBlobRejected)
        ));
    }

    #[test]
    fn blob_on_retired_key_is_reported_and_still_opens() {
        let old =
            KeyRegistry::from_pairs(vec![("v1".to_string(), [7u8; 32])], "v1".to_string()).unwrap();
        let sealed = old.seal_blob(b"scan").unwrap();
        let registry = registry();
        assert_eq!(
            registry.blob_state(&sealed),
            BlobState::Sealed { active_key: false }
        );
        assert_eq!(registry.open_blob(&sealed).unwrap(), b"scan");
    }

    #[test]
    fn tampered_blob_is_rejected() {
        let registry = registry();
        let mut sealed = registry.seal_blob(b"scan").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 0x01;
        assert!(registry.open_blob(&sealed).is_err());
    }
}
