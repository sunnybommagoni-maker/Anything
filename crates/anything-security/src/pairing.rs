use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::Utc;
use hmac::{Hmac, Mac};
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::Sha256;
use uuid::Uuid;
use zeroize::Zeroizing;

use anything_protocol::{format_short_code, normalize_short_code, PairingPayload, Platform, PROTOCOL_VERSION};

use crate::{DeviceIdentity, SecurityError};

type HmacSha256 = Hmac<Sha256>;

const CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

#[derive(Clone)]
struct ActivePairingToken {
    secret: Zeroizing<[u8; 32]>,
    short_code: String,
    expires_at_unix_ms: i64,
    used: bool,
}

/// Result returned when generating a temporary pairing token/QR payload.
#[derive(Debug, Clone)]
pub struct IssuedPairing {
    pub payload: PairingPayload,
    pub qr_uri: String,
}

/// Manages ephemeral single-use pairing tokens, short codes, and replay protection.
#[derive(Clone, Default)]
pub struct PairingTokenManager {
    inner: Arc<RwLock<PairingState>>,
}

#[derive(Default)]
struct PairingState {
    tokens: HashMap<String, ActivePairingToken>,
    short_code_index: HashMap<String, String>,
    burned_tokens: HashSet<String>,
}

impl PairingTokenManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Generates a temporary single-use pairing token and [`PairingPayload`].
    /// Never includes any long-term private key.
    pub fn issue_pairing(
        &self,
        identity: &DeviceIdentity,
        display_name: &str,
        platform: Platform,
        addrs: Vec<String>,
        relay_url: Option<String>,
        ttl_secs: i64,
    ) -> Result<IssuedPairing, SecurityError> {
        let now_ms = Utc::now().timestamp_millis();
        let ttl_ms = ttl_secs.max(15) * 1000;
        let expires_at_unix_ms = now_ms + ttl_ms;

        let token_id = Uuid::new_v4().to_string();
        let mut secret = Zeroizing::new([0u8; 32]);
        OsRng.fill_bytes(&mut *secret);

        let mut code_chars = [0u8; 8];
        let mut rand_buf = [0u8; 8];
        OsRng.fill_bytes(&mut rand_buf);
        for i in 0..8 {
            code_chars[i] = CODE_ALPHABET[(rand_buf[i] as usize) % CODE_ALPHABET.len()];
        }
        let raw_code = std::str::from_utf8(&code_chars).unwrap_or("4829K7M2");
        let short_code = format_short_code(raw_code);
        let pairing_secret_b64 = URL_SAFE_NO_PAD.encode(*secret);

        let payload = PairingPayload {
            protocol_version: PROTOCOL_VERSION,
            device_id: identity.device_id().to_string(),
            display_name: display_name.to_string(),
            platform,
            fingerprint_hex: identity.fingerprint_hex().to_string(),
            addrs,
            relay_url,
            token_id: token_id.clone(),
            pairing_secret_b64,
            short_code: short_code.clone(),
            expires_at_unix_ms,
        };

        let qr_uri = anything_protocol::render_pairing_uri(&payload)?;

        let mut guard = self.inner.write().expect("pairing lock poisoned");
        Self::prune_expired_locked(&mut guard, now_ms);
        guard
            .short_code_index
            .insert(short_code.clone(), token_id.clone());
        guard.tokens.insert(
            token_id,
            ActivePairingToken {
                secret,
                short_code,
                expires_at_unix_ms,
                used: false,
            },
        );

        Ok(IssuedPairing { payload, qr_uri })
    }

    /// Verifies an incoming pairing proof and atomically consumes (burns) the token
    /// so it cannot be replayed.
    pub fn verify_and_consume(
        &self,
        token_or_code: &str,
        client_nonce: &[u8; 32],
        client_identity_pk: &[u8; 32],
        proof: &[u8; 32],
    ) -> Result<(), SecurityError> {
        self.verify_and_consume_at(
            token_or_code,
            client_nonce,
            client_identity_pk,
            proof,
            Utc::now().timestamp_millis(),
        )
    }

    /// Deterministic timestamp variant for unit and replay testing.
    pub fn verify_and_consume_at(
        &self,
        token_or_code: &str,
        client_nonce: &[u8; 32],
        client_identity_pk: &[u8; 32],
        proof: &[u8; 32],
        now_ms: i64,
    ) -> Result<(), SecurityError> {
        let mut guard = self.inner.write().expect("pairing lock poisoned");
        let normalized_code = normalize_short_code(token_or_code);

        let token_id = if guard.tokens.contains_key(token_or_code) {
            token_or_code.to_string()
        } else if let Some(mapped) = guard.short_code_index.get(&normalized_code) {
            mapped.clone()
        } else {
            return Err(SecurityError::InvalidOrExpiredPairing(
                "unknown or already consumed pairing token".into(),
            ));
        };

        if guard.burned_tokens.contains(&token_id) {
            return Err(SecurityError::InvalidOrExpiredPairing(
                "pairing token replay rejected".into(),
            ));
        }

        let entry = guard.tokens.get_mut(&token_id).ok_or_else(|| {
            SecurityError::InvalidOrExpiredPairing("pairing token not found".into())
        })?;

        if entry.used {
            return Err(SecurityError::InvalidOrExpiredPairing(
                "pairing token already used".into(),
            ));
        }
        if now_ms > entry.expires_at_unix_ms {
            let short_code = entry.short_code.clone();
            guard.tokens.remove(&token_id);
            guard.short_code_index.remove(&short_code);
            return Err(SecurityError::InvalidOrExpiredPairing(
                "pairing token expired".into(),
            ));
        }

        let mut mac = HmacSha256::new_from_slice(&*entry.secret)
            .map_err(|_| SecurityError::InvalidKey("hmac key error".into()))?;
        mac.update(b"anything-pair-v1");
        mac.update(client_nonce);
        mac.update(client_identity_pk);
        mac.verify_slice(proof).map_err(|_| {
            SecurityError::InvalidOrExpiredPairing("invalid pairing HMAC proof".into())
        })?;

        entry.used = true;
        let short_code = entry.short_code.clone();
        guard.burned_tokens.insert(token_id.clone());
        guard.tokens.remove(&token_id);
        guard.short_code_index.remove(&short_code);
        Ok(())
    }

    pub fn active_count(&self) -> usize {
        let now_ms = Utc::now().timestamp_millis();
        let mut guard = self.inner.write().expect("pairing lock poisoned");
        Self::prune_expired_locked(&mut guard, now_ms);
        guard.tokens.len()
    }

    fn prune_expired_locked(guard: &mut PairingState, now_ms: i64) {
        let expired: Vec<(String, String)> = guard
            .tokens
            .iter()
            .filter(|(_, v)| now_ms > v.expires_at_unix_ms || v.used)
            .map(|(k, v)| (k.clone(), v.short_code.clone()))
            .collect();
        for (tid, code) in expired {
            guard.tokens.remove(&tid);
            guard.short_code_index.remove(&code);
        }
    }
}

/// Computes `HMAC-SHA256(secret, "anything-pair-v1" || client_nonce || client_identity_pk)` from base64url secret.
pub fn compute_pairing_proof_from_b64(
    pairing_secret_b64: &str,
    client_nonce: &[u8; 32],
    client_identity_pk: &[u8; 32],
) -> Result<[u8; 32], SecurityError> {
    let secret = Zeroizing::new(
        URL_SAFE_NO_PAD
            .decode(pairing_secret_b64.trim())
            .map_err(|e| SecurityError::InvalidOrExpiredPairing(e.to_string()))?,
    );
    let mut mac = HmacSha256::new_from_slice(&secret)
        .map_err(|_| SecurityError::InvalidKey("hmac secret length invalid".into()))?;
    mac.update(b"anything-pair-v1");
    mac.update(client_nonce);
    mac.update(client_identity_pk);
    let out = mac.finalize().into_bytes();
    let mut proof = [0u8; 32];
    proof.copy_from_slice(&out);
    Ok(proof)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_token_prevents_replay_and_expiration() {
        let manager = PairingTokenManager::new();
        let server_id = DeviceIdentity::generate();
        let client_id = DeviceIdentity::generate();

        let issued = manager
            .issue_pairing(
                &server_id,
                "Laptop",
                Platform::Windows,
                vec!["127.0.0.1:48720".into()],
                None,
                60,
            )
            .unwrap();

        let nonce = [7u8; 32];
        let proof = compute_pairing_proof_from_b64(
            &issued.payload.pairing_secret_b64,
            &nonce,
            &client_id.public_key_bytes(),
        )
        .unwrap();

        // First verification succeeds.
        manager
            .verify_and_consume(&issued.payload.token_id, &nonce, &client_id.public_key_bytes(), &proof)
            .unwrap();

        // Replay must fail!
        assert!(manager
            .verify_and_consume(&issued.payload.token_id, &nonce, &client_id.public_key_bytes(), &proof)
            .is_err());

        // Expired token must fail!
        let issued2 = manager
            .issue_pairing(
                &server_id,
                "Laptop",
                Platform::Windows,
                vec!["127.0.0.1:48720".into()],
                None,
                30,
            )
            .unwrap();
        let proof2 = compute_pairing_proof_from_b64(
            &issued2.payload.pairing_secret_b64,
            &nonce,
            &client_id.public_key_bytes(),
        )
        .unwrap();
        assert!(manager
            .verify_and_consume_at(
                &issued2.payload.token_id,
                &nonce,
                &client_id.public_key_bytes(),
                &proof2,
                issued2.payload.expires_at_unix_ms + 1,
            )
            .is_err());
    }
}
