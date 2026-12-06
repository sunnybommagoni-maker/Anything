# Security Policy

Security is foundational to **Anything**. Because Anything transfers files and clipboard content across networks, every boundary treats peers as untrusted until cryptographically authenticated and explicitly authorized by the user.

## Security Guarantees

- **Transport Encryption & Mutual Authentication**: Ephemeral X25519 key exchange + Ed25519 transcript signatures + HKDF-SHA256 directional key derivation + ChaCha20-Poly1305 AEAD with monotonic 64-bit counter nonces.
- **No Sensitive Secrets in QR Codes**: QR pairing URIs carry only temporary single-use tokens (`tid` + `sec`), expiration timestamps, device ID/fingerprint, and candidate addresses — never long-term identity private keys.
- **Replay Protection**: Single-use pairing token ledger and session nonce checks prevent replay attacks.
- **Path Traversal & Malicious Filename Defense**: All incoming relative paths undergo strict canonical sanitization rejecting `..`, absolute roots, drive prefixes, control characters, Windows reserved names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`), and symlinks escaping destination boundaries.
- **No Silent File Exposure**: Remote file browsing is disabled by default; incoming transfers require explicit user acceptance unless an authenticated trusted device is explicitly opted into auto-accept.
- **Zero Telemetry / Zero Tracking**: No analytics SDKs, no phone-home behavior, and no cloud uploads during local transfers.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately to the maintainers via GitHub Security Advisories (or encrypted email once published by maintainers for your deployment) with:

- Affected component (`crates/*`, `apps/desktop`, `apps/android`, `apps/web`, `services/*`)
- Reproduction steps or proof-of-concept
- Potential impact and suggested remediation if known

We aim to acknowledge reports within 48 hours and publish coordinated advisories and fixes promptly.
