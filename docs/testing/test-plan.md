# Testing & Verification Architecture

Anything verifies correctness across five test categories in `tests/src/e2e_suite.rs`, crate unit tests, frontend Vitest suites, and Android JVM unit tests.

## Test Suites

1. **Unit Tests (Rust, TypeScript, Kotlin)**:
   - Wire framing (`anything-protocol`, `AnythingProtocol.kt`)
   - Path traversal & Windows reserved device name filtering (`anything-protocol`, `anything-security`, `@anything/shared`, `PathSafety.kt`)
   - Ed25519 identity persistence, X25519+HKDF+ChaCha20-Poly1305 handshake, single-use pairing replay guard (`anything-security`, `SecurityEngine.kt`)
   - Verified chunk bitsets & recovery checkpoint serialization (`anything-transfer`, `TransferEngine.kt`)
   - UI components & screen flows (`@anything/ui`, `@anything/desktop`, `@anything/web`)
2. **Integration Tests (`tests/src/e2e_suite.rs`)**:
   - `e2e_qr_pairing_folder_transfer_and_history`: Full `AnythingNode` A → B QR pairing, nested folder transfer (including 0-byte edge case), BLAKE3 verification, and history recording.
   - `e2e_broadcast_multi_device_and_clipboard_permissions`: Concurrent multi-recipient broadcast transfer and permission-gated clipboard sharing.
   - `e2e_resumable_transfer_skips_verified_chunks`: Verifies receiver checkpoint resumption skips already-verified chunks (`resumed_bytes > 0`) without retransmitting them.
   - `e2e_connection_fallback_to_encrypted_relay_and_signaling_rate_limit`: Verifies `ConnectionManager` fallback from unreachable `DirectLan` to `TurnRelay` (`services/relay`) and `services/signaling` per-IP rate limiting.
3. **Failure & Recovery Tests**:
   - `failure_rejection_pause_resume_and_cancel`: Verifies explicit transfer rejection writes zero bytes, live pause preserves `.anything.part` checkpoints, resume finishes cleanly, and cancel deletes staging artifacts.
4. **Security Tests**:
   - `security_adversarial_attacks_rejected`: Blocks `../` traversal offers before acceptance, detects `TrustStore` key mismatch impersonation, rejects tampered chunk BLAKE3 hashes, enforces `RemoteBrowseGate` default denial, and rejects expired QR pairing tokens.
5. **Stress & Performance Benchmarks**:
   - `stress_64mb_streaming_and_120_files_burst`: 64 MiB streaming encrypted transfer + 120-file folder burst.
   - `stress_1gb_streaming_transfer` (`#[ignore]`): 1 GiB bounded-memory encrypted streaming benchmark run explicitly in `--release`.
