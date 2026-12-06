# DEVELOPMENT.md — Anything Project Tracker

> Living engineering status tracker maintained across all implementation milestones.

## Current Milestone
**Milestone 7/8 Complete for Phase 1 + Web Receiver — Ready for Release Tagging & Native Linux/macOS/iOS CI**

## Architecture Decisions
1. **Wire Protocol (`ANY1`)**: Length-prefixed JSON control envelopes + zero-base64 binary chunk frames encrypted end-to-end inside `ChaCha20-Poly1305` AEAD streams (`crates/anything-protocol` + `crates/anything-security`).
2. **Cryptography**: Zero custom cryptography. Uses `ed25519-dalek`, `x25519-dalek`, `hkdf`, `sha2`, `hmac`, `chacha20poly1305`, and `blake3` (and BouncyCastle `bcprov-jdk18on` on Android with matching wire format).
3. **Discovery Strategy**: Dual local discovery (`mdns-sd` `_anything._tcp.local.` + per-interface subnet-directed UDP broadcast beacon fallback with virtual-adapter deprioritization and ephemeral bind port fallback) plus QR temporary pairing URIs (`anything://pair?...`), manual IP reconciliation, and signaling-registered short pairing codes (`ANY-XXXX-XXXX`).
4. **Transport Priority & Cross-Network Fallback**: `DirectLan` → `DirectPeerToPeer` → `NatTraversalP2p` → `TurnRelay`. Supports encrypted `ws://` and TLS `wss://` relay streams with async `OutQueue` backpressure, persistent background Relay Inbox listeners (`device:<id>`), and an embedded streaming HTTP `WebPortalServer` for browser sharing from anywhere.
5. **Streaming & Recovery**: Bounded-memory async single-pass streaming with `.anything.part` staging files, atomic JSON verified-chunk bitsets, and explicit receiver completion acknowledgements before marking outbound transfers complete.
6. **Desktop & Web Architecture**: Tauri 2 + React + TypeScript + Vite desktop app (`apps/desktop`) backed by `crates/anything-core` (subscribed to core events prior to node startup, deduplicated UI controls, remote short-code/URI/manual pairing, browser share links, live config reload); shared UI design system (`packages/ui`, `packages/shared`); Web Receiver/Sender (`apps/web`) over glare-free WebRTC DataChannels, STUN/TURN, `?room=&sig=` auto-join, and WebSocket signaling.
7. **Android Native Architecture**: Native Kotlin + Jetpack Compose + Material 3 app (`apps/android`) with sequential `NsdManager`, subnet UDP broadcast, `ShareReceiverActivity`, `TransferForegroundService`, SAF single-offer direct-URI streaming + Scoped Storage `MediaStore.Downloads`, strided/rotation-aware CameraX + ZXing QR scanning, OkHttp `ws://`/`wss://` Relay Inbox & Signaling clients, and BouncyCastle wire-compatible security.

## Completed Features
- [x] Git repository, MIT license, security policy, governance docs, GitHub templates, CI workflow
- [x] Core Rust crates (`anything-protocol`, `anything-security`, `anything-device`, `anything-discovery`, `anything-transport`, `anything-transfer`, `anything-core`, `anything-ffi`, `anything-cli`)
- [x] Embedded HTTP streaming `WebPortalServer` (`crates/anything-core`) + TLS (`wss://`) Relay Inbox & Signaling short-code registration for anywhere sharing
- [x] Optional `services/signaling` & `services/relay` servers with per-IP rate limiting and stale relay role replacement
- [x] `packages/shared` & `packages/ui` design system components + CSS light/dark theme tokens
- [x] `apps/desktop` (Tauri 2 Rust backend + deduplicated 5-tab lavender/violet UI + Remote Connect/Pair, Browser Share Link, Trust toggles, Clipboard inbox, live Settings reload + standalone Windows `anything-desktop.exe`)
- [x] `apps/web` (React + TypeScript + WebRTC DataChannel Web Receiver / Sender with `?room=&sig=` URL auto-join and STUN/TURN configuration)
- [x] `apps/android` (Native Kotlin + Jetpack Compose + CameraX QR Scanner + Share Sheet + Foreground Service + NSD + Remote Relay/Signaling + Scoped Storage Downloads + `app-debug.apk`)
- [x] `apps/ios` (Native SwiftUI + `AnythingKit` Swift Package using `CryptoKit` + `Network.framework` Bonjour `_anything._tcp` + `.github/workflows/release.yml` multi-OS CI)
- [x] Full unit, integration, remote relay streaming, browser portal, port-busy fallback, failure/pause/resume/cancel, security, Vitest, Android JVM unit test verification, signed Android release APK, signed Windows release executables, and user manual (`HOW_IT_WORKS_AND_USER_GUIDE.md`)

## In-Progress Features
- None.

## Pending Features (Phase 2 / Phase 3 Native OS Packaging)
- [ ] Native Linux `.deb` / `.AppImage` and macOS `.dmg` desktop bundles (requires Linux/macOS CI runners)
- [ ] Native iOS SwiftUI application consuming `crates/anything-ffi` (requires macOS/Xcode; iOS users supported today via `apps/web` WebRTC Receiver)
- [ ] Full folder synchronization (`FolderSyncPlanner` RFC) scheduled for post-v1 release

## Known Bugs / Limitations
- **iOS Native App**: Requires macOS/Xcode to compile. Mitigated via `crates/anything-ffi` C-ABI and `apps/web` WebRTC Receiver for iPhone/iPad Safari.
- **Linux / macOS Desktop**: Cross-platform Tauri 2 / Rust code paths implemented; native installers require native Linux/macOS runners.
- **Web Browsers**: Cannot send raw mDNS/UDP or open raw TCP sockets; uses QR/room code + optional WebSocket signaling + WebRTC DataChannel or Desktop `WebPortalServer` HTTP links.

## Test Results
- `cargo test --workspace --no-fail-fast` (debug): **25 passed, 0 failed, 1 ignored (`stress_1gb_streaming_transfer`)** across `anything-core` (1), `anything-device` (1), `anything-ffi` (1), `anything-protocol` (6), `anything-security` (4), `anything-transfer` (2), and `tests/e2e_suite.rs` (10 passed: QR pairing + nested folder transfer, broadcast + clipboard permissions, chunk-level resume, relay fallback + signaling rate limiting, rejection + live pause/resume + cancel, adversarial security attacks, 64 MiB + 120-file burst, port-busy fallback + manual peer migration + ping-before-send, remote short-code + >4 MiB encrypted relay streaming, and browser portal download/upload/text).
- `npm run typecheck`, `npm run test`, `npm run build`: **8 passed, 0 failed** (`@anything/shared` 3, `@anything/ui` 3, `@anything/desktop` 1, `@anything/web` 1) + Vite production builds (`apps/desktop/dist`, `apps/web/dist`, copied to `releases/web/`).
- `cargo build --release -p anything-core -p anything-signaling -p anything-relay`: built & Authenticode-signed (`CN=Yaswanth.B, O=Anything` self-signed cert) Windows executables (`anything-cli.exe`, `anything-signaling.exe`, `anything-relay.exe`).
- `cargo build --release --features custom-protocol --manifest-path apps/desktop/src-tauri/Cargo.toml`: built & Authenticode-signed (`CN=Yaswanth.B, O=Anything`) Windows desktop app (`releases/windows/anything-desktop.exe`).
- `apps/android`: `gradle-8.10.2 --no-daemon testDebugUnitTest assembleDebug assembleRelease` passed (**5/5 `AnythingAndroidTests` passed**, 0 failed) and assembled signed release APK (`releases/android/anything-android-signed.apk`, `CN=Yaswanth.B`).
