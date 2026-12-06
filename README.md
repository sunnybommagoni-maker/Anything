# Anything

### Share anything. With any device.

**Created & Signed by:** `Yaswanth.B` · **License:** [MIT](LICENSE) · **Repo:** https://github.com/sunnybommagoni-maker/Anything

**Anything** is a production-oriented, open-source, privacy-first, local-first & remote-capable universal file-sharing and device communication application. Transfer files, folders, text, images, videos, documents, and clipboard snippets across devices without mandatory accounts, ads, tracking, or unnecessary cloud uploads.

> **Complete Manual & Architecture Reference:** Read **[HOW_IT_WORKS_AND_USER_GUIDE.md](HOW_IT_WORKS_AND_USER_GUIDE.md)** for full step-by-step instructions (LAN Wi-Fi, Browser Share Links, Internet/Anywhere Relay, Android Share Sheet, WebRTC, and CLI) plus the deep technical walkthrough.

---

## Key Features

- **Universal Cross-Platform Ecosystem**:
  - **Windows / Desktop** (`apps/desktop`): Native Tauri 2 + React + TypeScript application powered by the Rust `anything-core` engine.
  - **Android** (`apps/android`): Native Kotlin + Jetpack Compose application with `NsdManager` discovery, Share Sheet (`ACTION_SEND` / `ACTION_SEND_MULTIPLE`), Foreground Service (`dataSync`), Storage Access Framework streaming, and ZXing/CameraX QR pairing.
  - **Web Receiver & Sender** (`apps/web`): Browser-based React + TypeScript + WebRTC DataChannel peer for instant sharing with browsers, iPhones/iPads, Linux, or macOS without native installation.
  - **Headless Daemon & CLI** (`crates/anything-core`, `anything-cli`): Terminal daemon, pairing URI generator, file sender, and JSON diagnostics.
- **Intelligent Multi-Mechanism Discovery**:
  - mDNS / DNS-SD (`_anything._tcp.local.`)
  - UDP LAN broadcast beacon fallback (port `48721`)
  - Ephemeral QR code pairing (`anything://pair?...`) & short pairing codes (`ANY-XXXX-XXXX`)
  - Manual IP:port endpoint pairing & automatic deduplication by `device_id`
- **Automatic Transport Priority & Fallback**:
  1. Direct local network (`DirectLan`)
  2. Direct peer-to-peer (`DirectPeerToPeer`)
  3. NAT-traversal assisted (`NatTraversalP2p` via WebRTC / signaling)
  4. Optional encrypted relay (`TurnRelay` via `services/relay` — relay sees only ciphertext)
- **Streaming, Bounded-Memory & Resumable Transfers**:
  - Streams files and nested folders in bounded chunks (512 KiB default; never loads large files into RAM)
  - Per-chunk and whole-file **BLAKE3** integrity verification
  - Crash- and disconnect-safe `.anything.part` staging + atomic JSON verified-chunk bitsets for true chunk-level resume
  - Priority queue, concurrent transfers, pause/resume/cancel/retry, speed & ETA estimation, and conflict policies (`Rename`, `Overwrite`, `Skip`)
- **Security by Default**:
  - Persistent **Ed25519** device identity + **X25519** ephemeral ECDH + **HKDF-SHA256** + **ChaCha20-Poly1305** AEAD with monotonic counter nonces
  - Single-use replay-protected pairing tokens (QR codes never contain private identity keys)
  - Key-pinned `TrustStore` with revocable trust and per-device permissions
  - Strict path-traversal and Windows reserved-name sanitizer (`..`, drive letters, UNC paths, symlinks escaping root, `CON`, `NUL`, `COM1..9`, `LPT1..9`)
  - Remote browsing disabled by default; explicit acceptance required before saving files

---

## Supported Platforms & Honest Limitations

| Platform | Phase | Status | Discovery & Transport | Notes |
|----------|-------|--------|-----------------------|-------|
| **Windows Desktop** | Phase 1 | Built & Verified | mDNS + UDP + TCP AEAD + Optional Relay | Tauri 2 + React + Rust |
| **Android** | Phase 1 | Built & Unit-Tested + APK | `NsdManager` + UDP + TCP AEAD + SAF + Share Sheet | Foreground service (`dataSync`) |
| **Web Receiver / Sender** | Phase 3 | Built & Verified | QR/Room Code + WebSocket Signaling + WebRTC DataChannel | Sandbox forbids raw mDNS/TCP |
| **Linux / macOS Desktop** | Phase 2 | Cross-Platform Core Ready | Shares `apps/desktop` Tauri 2 + Rust core | Native `.deb`/`.dmg` packaging requires native OS CI |
| **iOS** | Phase 3 | C-ABI (`anything-ffi`) + Web Bridge | Safari/Web Receiver works today via WebRTC | Native SwiftUI binary requires macOS/Xcode |

See [docs/development/platform-support.md](docs/development/platform-support.md) for full details.

---

## Repository Structure

```
anything/
├── apps/
│   ├── desktop/            # Tauri 2 + React + Vite desktop application
│   ├── android/            # Native Kotlin + Jetpack Compose Android app
│   └── web/                # React + WebRTC browser receiver/sender
├── crates/
│   ├── anything-protocol/  # Framing, control/chunk codecs, QR URIs, path safety
│   ├── anything-security/  # Ed25519, X25519, ChaCha20-Poly1305, TrustStore, ReplayGuard
│   ├── anything-device/    # Device registry, endpoint deduplication, lifecycle
│   ├── anything-discovery/ # mDNS/DNS-SD + UDP LAN beacon + QR/manual registration
│   ├── anything-transport/ # Connection priority, fallback, network adapter, relay client
│   ├── anything-transfer/  # Streaming chunks, BLAKE3, queue, pause/resume/recovery
│   ├── anything-core/      # Unified 17-module orchestrator + anything-cli
│   └── anything-ffi/       # C-ABI exports for iOS/Swift and native integrations
├── services/
│   ├── signaling/          # Optional rate-limited WebSocket signaling & code lookup
│   └── relay/              # Optional rate-limited encrypted-tunnel relay server
├── packages/
│   ├── shared/             # Shared TypeScript models, QR URI codec, path safety
│   └── ui/                 # Minimalist light/dark UI component library
├── docs/                   # Architecture, threat model, build & testing docs
└── tests/                  # End-to-end, failure, security, and streaming stress suite
```

---

## Quick Start & Build Instructions

- **Standalone Windows Desktop (`.exe`), Signed Android `.apk`, & Web Bundle (`releases/`)**:
  - Windows Desktop App: [`releases/windows/anything-desktop.exe`](releases/windows/anything-desktop.exe)
  - Windows CLI / Signaling / Relay: [`releases/windows/anything-cli.exe`](releases/windows/anything-cli.exe), [`releases/windows/anything-signaling.exe`](releases/windows/anything-signaling.exe), [`releases/windows/anything-relay.exe`](releases/windows/anything-relay.exe)
  - Signed Android APK (`CN=Yaswanth.B`): [`releases/android/anything-android-signed.apk`](releases/android/anything-android-signed.apk)
  - Browser Web App (`apps/web`): [`releases/web/`](releases/web/)

### 1. Run Standalone Windows App (`.exe`) or Core Test Suite

To rebuild the Windows executable from source:

```powershell
npm install
npm run build
cargo build --release --features custom-protocol --manifest-path apps/desktop/src-tauri/Cargo.toml
```

Run the Rust workspace test suite:

```bash
cargo test --workspace
```

Run the optional signaling and relay servers (only needed for browser/NAT-traversal sessions, never for local LAN sharing):

```bash
cargo run -p anything-signaling
cargo run -p anything-relay
```

### 2. Test & Build Frontend Packages, Desktop UI & Web App

```bash
npm install
npm run typecheck
npm run test
npm run build
```

### 3. Build & Test Android (`apps/android`)

With `ANDROID_HOME` configured to your Android SDK (`app-debug.apk` output at `apps/android/app/build/outputs/apk/debug/app-debug.apk`):

```bash
cd apps/android
gradle testDebugUnitTest assembleDebug
```

### 4. macOS & iOS (`apps/desktop` & `apps/ios`)

- **macOS Desktop**: Shares `apps/desktop/src-tauri` (with `Info.plist` Bonjour/Local Network usage keys). Build `.app`/`.dmg` on macOS via `cargo tauri build` or `.github/workflows/release.yml`.
- **iOS (`apps/ios`)**: Native SwiftUI + `AnythingKit` (`CryptoKit` + `Network.framework` `_anything._tcp`) project configured with `Package.swift` and `project.yml`. On a Mac with Xcode, run `swift test` and `xcodegen generate` (automated in `.github/workflows/release.yml`).

---

## Architecture, Privacy & Security

- **Architecture Overview**: [docs/architecture/overview.md](docs/architecture/overview.md)
- **Threat Model & Cryptographic Spec**: [docs/security/threat-model.md](docs/security/threat-model.md)
- **Testing & Benchmarks**: [docs/testing/test-plan.md](docs/testing/test-plan.md)
- **Living Status Tracker**: [DEVELOPMENT.md](DEVELOPMENT.md)
- **Security Policy**: [SECURITY.md](SECURITY.md)

### Privacy Commitment
- Zero mandatory user accounts
- Zero cloud uploads for local transfers
- Zero telemetry, analytics, or advertisements
- Zero remote filesystem access without explicit per-folder opt-in

---

## Verified Benchmarks (`--release`)

Measured on Windows x64 (`tests/src/e2e_suite.rs`, full ChaCha20-Poly1305 AEAD + per-chunk & whole-file BLAKE3 verification + disk staging):
- **64 MiB encrypted streaming + 120-file burst**: `1.66s` (**38.6 MiB/s**)
- **1 GiB encrypted streaming**: `10.54s` (**97.1 MiB/s**)

---

## Contributing, Attribution & License

Created by **Yaswanth.B**. Contributions are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) before opening a pull request.

Licensed under the [MIT License](LICENSE).
