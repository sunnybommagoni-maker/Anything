# Anything — Security Model & Threat Analysis

## 1. Cryptographic Primitives

Anything never invents cryptographic algorithms. All implementations rely on vetted, standard primitives:

| Function | Rust Crate | Android / JVM |
|----------|------------|---------------|
| Long-term Identity Signing | `ed25519-dalek` (Ed25519) | BouncyCastle `Ed25519Signer` |
| Ephemeral Key Agreement | `x25519-dalek` (X25519) | BouncyCastle `X25519Agreement` |
| Key Derivation | `hkdf` + `sha2` (HKDF-SHA256) | BouncyCastle `HKDFBytesGenerator(SHA256)` |
| Pairing Proof MAC | `hmac` + `sha2` (HMAC-SHA256) | JCA / BouncyCastle `HmacSHA256` |
| Transport Encryption | `chacha20poly1305` (ChaCha20-Poly1305) | BouncyCastle `ChaCha20Poly1305` |
| Chunk & File Integrity | `blake3` (BLAKE3) | BouncyCastle `Blake3Digest` |
| Randomness | `rand` (`OsRng`) | `java.security.SecureRandom` |

## 2. Handshake & Session Key Establishment

1. **Identity Binding**: Every device owns a persistent Ed25519 keypair stored locally. Its `device_id` is the first 16 bytes (32 hex chars) of `SHA-256("anything-device-id-v1" || ed25519_pk)`.
2. **Mutual Authentication**:
   - Initiator sends `ClientHello` with `identity_pk`, ephemeral `X25519` public key, 32-byte `nonce`, and optional `pairing_proof = HMAC(pairing_secret, "anything-pair-v1" || client_nonce || client_identity_pk)`.
   - Responder checks pairing token validity (single-use + non-expired via `ReplayGuard`) or `TrustStore` membership, then replies with `ServerHello` containing its `identity_pk`, ephemeral `X25519` public key, `nonce`, and `Ed25519` signature over the full transcript hash.
   - Initiator verifies responder's `identity_pk` (against QR fingerprint if QR-paired, or `TrustStore`), verifies the signature, and sends `ClientAuth` signing the extended transcript hash.
3. **Directional AEAD Keys**:
   - Both sides verify X25519 shared secret is non-zero.
   - `HKDF-SHA256(salt = transcript_hash_2, ikm = shared_secret)` produces `c2s_key` (32B), `s2c_key` (32B), `session_id` (16B), and a 6-digit `sas_code` for out-of-band confirmation.
   - Frame nonces use a 4-byte direction tag (`0x00000000` c2s, `0x00000001` s2c) + strictly monotonic `u64` counter (`<=` counters rejected immediately to block replay or reordering).

## 3. Threats & Mitigations

| Threat | Mitigation |
|--------|------------|
| Passive network sniffing on public/LAN Wi-Fi | Full ChaCha20-Poly1305 AEAD transport encryption; mDNS broadcasts only sanitized device ID, display name, platform, and capability tags. |
| Rogue relay server reading files | End-to-end session handshake runs inside the relay tunnel; `services/relay` sees only opaque ciphertext packets. |
| Stolen QR code replayed later | QR codes contain ephemeral `tid`/`sec` only, expire quickly (default 300s), and are burned upon first successful handshake via `ReplayGuard`. |
| Path traversal (`../../.ssh/authorized_keys`, `C:\Windows\...`, `CON`) | `sanitize_relative_path` rejects `..`, absolute/root prefixes, drive prefixes, control/null chars, Windows reserved device names, and trailing dots/spaces. Symlinks escaping root are never followed. |
| Unsolicited file spam | Incoming transfers require explicit user approval (`Accept` / `Reject`). `auto_accept` is `false` by default and applies only to explicitly trusted devices if enabled. |
| Corrupt or tampered chunks | Each chunk carries a BLAKE3 hash verified before persisting; whole-file BLAKE3 is verified before atomic rename from `.anything.part.<id>`. |
| Memory exhaustion / DoS via huge files | Transfers stream via bounded chunks (512 KiB default) and bounded inflight windows; frame sizes are strictly capped (`MAX_FRAME_BYTES`). |
| Signaling / Relay abuse | Token-bucket per-IP rate limiting + room/connection quotas + max frame limits on `services/signaling` and `services/relay`. |
