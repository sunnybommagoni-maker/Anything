use std::fs;
use std::path::Path;

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::SecurityError;

/// Persistent Ed25519 cryptographic device identity.
#[derive(Clone)]
pub struct DeviceIdentity {
    signing_key: SigningKey,
    verifying_key: VerifyingKey,
    device_id: String,
    fingerprint_hex: String,
    fingerprint_short: String,
}

#[derive(Serialize, Deserialize)]
struct PersistedIdentity {
    version: u16,
    ed25519_secret_hex: String,
}

/// Derives canonical 32-char lowercase hex `device_id` from an Ed25519 public key.
pub fn derive_device_id(public_key: &[u8; 32]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"anything-device-id-v1");
    hasher.update(public_key);
    let digest = hasher.finalize();
    hex::encode(&digest[..16])
}

/// Derives full SHA-256 hex fingerprint of an Ed25519 public key.
pub fn derive_fingerprint_hex(public_key: &[u8; 32]) -> String {
    let digest = Sha256::digest(public_key);
    hex::encode(digest)
}

/// Formats a human-readable 16-hex-char grouped fingerprint (`XXXX-XXXX-XXXX-XXXX`).
pub fn derive_short_fingerprint(public_key: &[u8; 32]) -> String {
    let fp = derive_fingerprint_hex(public_key).to_ascii_uppercase();
    format!("{}-{}-{}-{}", &fp[0..4], &fp[4..8], &fp[8..12], &fp[12..16])
}

impl DeviceIdentity {
    /// Generates a fresh Ed25519 identity using the OS cryptographic RNG.
    pub fn generate() -> Self {
        let mut csprng = OsRng;
        let signing_key = SigningKey::generate(&mut csprng);
        Self::from_signing_key(signing_key)
    }

    /// Constructs a [`DeviceIdentity`] from raw 32-byte Ed25519 secret seed bytes.
    pub fn from_secret_bytes(secret: &[u8; 32]) -> Self {
        let signing_key = SigningKey::from_bytes(secret);
        Self::from_signing_key(signing_key)
    }

    fn from_signing_key(signing_key: SigningKey) -> Self {
        let verifying_key = signing_key.verifying_key();
        let pk_bytes = verifying_key.to_bytes();
        let device_id = derive_device_id(&pk_bytes);
        let fingerprint_hex = derive_fingerprint_hex(&pk_bytes);
        let fingerprint_short = derive_short_fingerprint(&pk_bytes);
        Self {
            signing_key,
            verifying_key,
            device_id,
            fingerprint_hex,
            fingerprint_short,
        }
    }

    /// Loads an identity from `path`, or generates and persists one atomically if missing.
    pub fn load_or_create(path: &Path) -> Result<Self, SecurityError> {
        if path.exists() {
            let raw = Zeroizing::new(fs::read_to_string(path)?);
            let parsed: PersistedIdentity = serde_json::from_str(&raw)?;
            let decoded = Zeroizing::new(
                hex::decode(parsed.ed25519_secret_hex.trim())
                    .map_err(|e| SecurityError::InvalidKey(e.to_string()))?,
            );
            let secret: [u8; 32] = decoded
                .as_slice()
                .try_into()
                .map_err(|_| SecurityError::InvalidKey("expected 32-byte Ed25519 seed".into()))?;
            return Ok(Self::from_secret_bytes(&secret));
        }

        let id = Self::generate();
        id.save(path)?;
        Ok(id)
    }

    /// Saves the device identity to `path` atomically (creating parent directories).
    pub fn save(&self, path: &Path) -> Result<(), SecurityError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let secret_bytes = Zeroizing::new(self.signing_key.to_bytes());
        let persisted = PersistedIdentity {
            version: 1,
            ed25519_secret_hex: hex::encode(*secret_bytes),
        };
        let json = Zeroizing::new(serde_json::to_string_pretty(&persisted)?);
        let tmp = path.with_extension("key.tmp");
        fs::write(&tmp, json.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn fingerprint_hex(&self) -> &str {
        &self.fingerprint_hex
    }

    pub fn fingerprint_short(&self) -> &str {
        &self.fingerprint_short
    }

    pub fn public_key_bytes(&self) -> [u8; 32] {
        self.verifying_key.to_bytes()
    }

    pub fn public_key_hex(&self) -> String {
        hex::encode(self.verifying_key.to_bytes())
    }

    pub fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.signing_key.sign(message).to_bytes()
    }

    pub fn verify_with_public_key(
        public_key: &[u8; 32],
        message: &[u8],
        signature: &[u8; 64],
    ) -> Result<(), SecurityError> {
        let vk = VerifyingKey::from_bytes(public_key)
            .map_err(|e| SecurityError::InvalidKey(e.to_string()))?;
        let sig = Signature::from_bytes(signature);
        vk.verify(message, &sig)
            .map_err(|_| SecurityError::HandshakeFailed("Ed25519 signature invalid".into()))
    }
}

impl std::fmt::Debug for DeviceIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceIdentity")
            .field("device_id", &self.device_id)
            .field("fingerprint_short", &self.fingerprint_short)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_persistence_and_signature_verification() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("device.key.json");
        let id1 = DeviceIdentity::load_or_create(&path).unwrap();
        let id2 = DeviceIdentity::load_or_create(&path).unwrap();
        assert_eq!(id1.device_id(), id2.device_id());
        assert_eq!(id1.public_key_bytes(), id2.public_key_bytes());

        let msg = b"anything handshake test";
        let sig = id1.sign(msg);
        DeviceIdentity::verify_with_public_key(&id2.public_key_bytes(), msg, &sig).unwrap();
        assert!(DeviceIdentity::verify_with_public_key(
            &id2.public_key_bytes(),
            b"tampered",
            &sig
        )
        .is_err());
    }
}
