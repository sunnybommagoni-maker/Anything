# Changelog

All notable changes to **Anything** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-06

### Added
- **Repository & Documentation**: MIT `LICENSE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `DEVELOPMENT.md`, GitHub issue/PR templates, CI matrix workflow, and architecture/security/platform/testing docs.
- **Core Rust Workspace (`crates/*`)**:
  - `anything-protocol`: Hybrid JSON-control / raw-binary-chunk wire codec, `anything://pair` QR URI codec, short code normalizer, and strict path safety validator.
  - `anything-security`: Ed25519 device identity, X25519+Ed25519 mutually-authenticated handshake, HKDF-SHA256 directional key derivation, ChaCha20-Poly1305 AEAD streams with monotonic nonces, single-use replay-guarded pairing tokens, key-pinned `TrustStore`, and symlink/traversal-safe destination resolver.
  - `anything-device`: Deduplicated `DeviceManager` unifying discovery, pairing, trust, and connection state.
  - `anything-discovery`: `mdns-sd` (`_anything._tcp.local.`) + UDP LAN beacon fallback (`48721`) + QR/manual endpoints + stale device expiry.
  - `anything-transport`: Priority connection engine (`DirectLan` → `DirectPeerToPeer` → `NatTraversalP2p` → `TurnRelay`), automatic fallback, network interface adapter, and WebSocket `RelayClient`.
  - `anything-transfer`: Bounded-memory streaming chunked engine, per-chunk & whole-file BLAKE3 verification, recursive folder transfer, priority queue, pause/resume/cancel/retry, and crash-safe `.anything.part` + verified-chunk bitset recovery.
  - `anything-core` & `anything-cli`: Unified 17-module `AnythingNode` orchestrator, permission-gated clipboard sharing, persistent transfer history, notifications, diagnostics snapshot, and opt-in future extension gates.
  - `anything-ffi`: C-ABI exports for device identity, pairing URI parsing, and path sanitization.
- **Optional Infrastructure (`services/signaling`, `services/relay`)**: Rate-limited WebSocket signaling + short-code rendezvous and opaque ciphertext relay servers.
- **Design System & Apps**:
  - `packages/shared` & `packages/ui`: Light/dark theme tokens and reusable accessible UI component library.
  - `apps/desktop`: Tauri 2 + React + TypeScript lavender-violet desktop UI matching reference design (`Home`, `Transfers`, `Devices`, `History`, `Settings`, Send/Receive modals, `This device` highlight, `Refresh` sweep, and embedded `custom-protocol` Windows `anything-desktop.exe` build).
  - `apps/web`: React + TypeScript WebRTC DataChannel Web Receiver & Sender with QR room pairing.
  - `apps/android`: Native Kotlin + Jetpack Compose Android app matching mobile reference UI with `NsdManager`, `ShareReceiverActivity`, `TransferForegroundService`, SAF streaming, ZXing + CameraX live QR scanner, adaptive launcher icon, runtime permissions, and `app-debug.apk`.
  - `apps/ios`: Complete SwiftUI + `AnythingKit` Swift Package (`CryptoKit` + `Network.framework` `_anything._tcp`) and multi-OS `.github/workflows/release.yml`.
- **Verification**: Workspace unit, E2E (including port-busy fallback, remote short-code relay streaming, and browser portal), relay fallback, signaling rate-limit, failure/pause/resume/cancel, adversarial security, Vitest, and Android JVM unit tests.

### Fixed & Improved (Real-World Connectivity, Anywhere Sharing, & UI Polish)
- **Local & Cross-Network Connectivity**: Fixed multi-interface Windows subnet broadcast routing and virtual adapter ranking (`anything-discovery`, `anything-device`), ephemeral port fallback when `48720` is busy, manual peer migration on handshake, TLS (`wss://`) relay/signaling transport with async `OutQueue` backpressure (`anything-transport`), persistent background Relay Inbox listeners (`device:<id>`), Signaling short-code registration/lookup (`SignalingClient`, `services/signaling`), and stale relay role eviction (`services/relay`).
- **Embedded Browser Portal**: Added `WebPortalServer` (`crates/anything-core`) for HTTP streaming downloads, uploads, and text exchange from any browser without installing an app.
- **Transfer Correctness**: Fixed false sender completion before receiver ACK verification, preserved pairing tokens across diagnostic pings, fixed inverted `auto_accept` policy checks, eliminated double BLAKE3 hashing, and added interactive CLI transfer acceptance prompts.
- **Desktop, Web, Android & iOS Apps**: Subscribed Tauri events before node startup and relaxed CSP for `ws:`/`wss:`/`ipc:`; deduplicated buttons across Desktop and Android UIs; added Connect/Pair modal (Short Code / URI / Manual IP), Browser Share Link, Trust controls, Clipboard Inbox, and live Settings reload; fixed WebRTC offer glare + `?room=&sig=` auto-join + STUN/TURN support; fixed Android SAF direct-URI single-offer multi-file streaming, Scoped Storage `MediaStore.Downloads` saves, strided/rotated CameraX ZXing QR decoding, sequential NSD resolution, and OkHttp Remote Relay/Signaling clients; updated iOS `Protocol.swift` and `AnythingApp.swift` tabs and file importer.
- **Branding, Signing & Documentation**: Unified uploaded `#7A00D1` / `#C788FF` logo and color tokens across all UIs, favicons, desktop `.ico`/`.png`, embedded HTTP portal, Android adaptive icons, and SwiftUI views; added creator attribution (`Created by Yaswanth.B`) across manifests/UI/PE metadata; signed Android release APK and Windows executables (`CN=Yaswanth.B`); added comprehensive [HOW_IT_WORKS_AND_USER_GUIDE.md](HOW_IT_WORKS_AND_USER_GUIDE.md) and pre-built deliverables in `releases/`.
- **Bidirectional Mobile↔PC, Speed, UPnP/Personal Relay, Browser Link QR & Simplified UI**:
  - **Bidirectional Discovery & Handshake**: Exchanged peer `listen_port` inside authenticated `ANY1` handshakes so incoming transfers from mobile auto-register/upgrade return endpoints cleanly, published full multi-IP `"ips"` TXT records over mDNS, and added subnet-matching ranking + parallel TCP racing on Android.
  - **Windows Firewall Helper**: Added `check_windows_firewall` / `allow_windows_firewall` + top warning banner **"Fix Firewall Now"** on Desktop to unblock Mobile→Laptop (`:48720`) and Browser Link (`:48724`) inbound traffic on multi-homed Windows networks.
  - **High-Throughput Transfers**: Upgraded Rust and Android streaming pipelines with `1–2 MiB` adaptive chunks on fast LAN links, coalesced single-syscall AEAD writes, batched per-16/32-chunk recovery persistence, persistent `RandomAccessFile` handles on Android, reused `ChaCha20Poly1305` cipher instances, `1 MiB+` buffered sockets/relay frames, `256`-slot relay queues, and `512 KiB` HTTP `Range` portal streaming.
  - **Long-Distance & Browser Upgrades**: Added pure-Tokio SSDP UPnP-IGD port mapping + external WAN detection (`nat_upnp.rs`), in-process **Personal Relay/Signaling Server** toggle in Desktop Settings, live **Test Remote Connection** checks on Desktop & Android, scannable **Browser Link QR Code + Multi-IP Selector**, automatic **Incoming Transfer Request** popup dialog on Android, and **Direct P2P Code (No Server Needed)** serverless WebRTC pairing in `apps/web`.
