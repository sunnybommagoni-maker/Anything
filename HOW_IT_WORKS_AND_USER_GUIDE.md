# Anything — Complete User Manual & Technical Architecture Guide

**Share anything. With any device.**  
**Version:** `0.1.0` · **Created & Signed by:** `Yaswanth.B` · **License:** MIT  
**Repository:** https://github.com/sunnybommagoni-maker/Anything

---

## Visual Brand System

All official Anything apps (Windows Desktop, Android, Web Receiver/Sender, Embedded Browser Portal, and iOS/macOS SwiftUI) use the unified Anything logo and palette:

| Token | Hex | Usage |
|-------|-----|-------|
| Primary Brand Purple | `#7A00D1` | Logo `'A'` mark, primary buttons, active controls, Send card accent |
| Secondary Lavender | `#C788FF` | Logo center star, gradient highlights, dark-mode primary accents |
| Gradient Start | `#9B4DFF` | Light-theme Send hero card gradient (`#9B4DFF` → `#7A00D1`) |
| Alabaster Canvas | `#FBF9FF` | App window and card backdrop canvas |
| Soft Sidebar / Tile | `#F5EEFF` / `#F3EBFF` | Sidebar surfaces, device icon tiles, secondary action backgrounds |
| Pill Highlight | `#EAD9FF` | Active navigation pill, radial hero glow |

---

## Included Ready-to-Use Releases (`releases/`)

Pre-built deliverables in [`releases/`](releases/) allow immediate installation without building from source:

| Deliverable | File Path | Target OS / Environment |
|-------------|-----------|-------------------------|
| **Windows Desktop App** | [`releases/windows/anything-desktop.exe`](releases/windows/anything-desktop.exe) | Windows 10/11 x64 (Tauri 2 standalone `.exe`, WebView2 built-in on modern Windows) |
| **Windows CLI Tool** | [`releases/windows/anything-cli.exe`](releases/windows/anything-cli.exe) | Windows x64 terminal daemon, sender, URI generator & diagnostics |
| **Signaling Server** | [`releases/windows/anything-signaling.exe`](releases/windows/anything-signaling.exe) | Optional WebSocket short-code & WebRTC rendezvous server (`:48723`) |
| **Encrypted Relay Server** | [`releases/windows/anything-relay.exe`](releases/windows/anything-relay.exe) | Optional opaque-ciphertext WAN relay server (`:48722`) |
| **Signed Android APK** | [`releases/android/anything-android-signed.apk`](releases/android/anything-android-signed.apk) | Android 8.0+ (API 26+), signed by `CN=Yaswanth.B` |
| **Browser Web App** | [`releases/web/`](releases/web/) | Static HTML/JS/CSS bundle for any static host or local web server (Chrome, Edge, Safari, Firefox, iOS, macOS, Linux) |

> **macOS & iOS Builds:** Native macOS `.dmg` and signed iOS `.ipa` artifacts require Apple macOS/Xcode hardware and are configured via [`.github/workflows/release.yml`](.github/workflows/release.yml) and [`apps/ios/`](apps/ios/). On iOS and macOS today, use either **Anything Web** ([`releases/web/`](releases/web/)) or Desktop **Browser Share Link** with zero installation.

---

# Part 1 — How to Use Anything

## 1. Local Wi-Fi / LAN Sharing (Zero Internet Required)

Use this mode whenever both devices are on the same Wi-Fi router, Ethernet LAN, or mobile hotspot. **Nothing ever leaves your local network.**

### Desktop (`anything-desktop.exe`) → Desktop or Android
1. Open **Anything** on both devices.
2. Within 1–3 seconds, nearby devices appear under **Nearby Devices** via mDNS (`_anything._tcp.local.`) and per-interface UDP broadcast (`48721`). Click **Refresh** if you just joined the network.
3. Click **Send** (or drag files/folders directly onto the **Drag & drop files here to send** box).
4. Choose **Browse Files** or **Browse Folder**, optionally type a quick text snippet, pick one or more destination devices, and click **Start Encrypted Transfer**.
5. On the receiving device, open **Receive** (or the incoming notification prompt), verify the **SAS verification code**, and click **Accept**.
6. Saved files go to `Downloads/Anything` by default (customizable in **Settings → Identity & Storage**).

### Android (`anything-android-signed.apk`) → Any Device
- **From inside Anything:** Tap **Send**, tap **Pick Files** or **Pick Folder**, select the recipient device, and tap **Start Encrypted Transfer**.
- **From Android Share Sheet (any app):** In Photos, Files, WhatsApp, or Chrome, tap **Share → Send with Anything** (`ShareReceiverActivity` supports single files, multiple files, and shared text).
- **Accepting transfers:** Tap **Receive** or check pending prompts on screen, verify the sender name and **SAS code**, and tap **Accept**. Android saves received files into public **`Downloads/Anything`** via `MediaStore` Scoped Storage (visible immediately in any Android Files app).

---

## 2. Connecting Devices Manually or via QR Code

If multicast/broadcast discovery is blocked (e.g., guest Wi-Fi isolation, VPN, or corporate VLAN):

1. On the **Receiver**, click **Receive** to display:
   - Scannable **QR Code** (`anything://pair?...`)
   - Ephemeral **Short Code** (`ANY-XXXX-XXXX`)
2. On the **Sender**:
   - **Android:** Tap the top-right **QR Scanner** icon (CameraX) and point at the QR screen, OR paste the URI / Short Code / Manual IP in **Connect / Pair**.
   - **Desktop:** Open **Devices → Connect / Pair**, paste either the `anything://pair?...` URI, a **Short Code**, or enter a direct **`IP:48720`** endpoint manually.

---

## 3. Sharing with Any Browser (iPhone, iPad, Mac, Linux, Chromebook)

Desktop includes an embedded streaming HTTP portal (`WebPortalServer`, default port `48724`) so **any device with a web browser can download or upload files directly**:

1. On **Desktop**, open **Send** (or click **Browser Link** on Home).
2. Optionally pick the files/folders you want the browser device to download.
3. Click **Create Browser Share Link**.
4. Share the generated URL or scan its QR code from iPhone Safari, macOS, Linux, or any browser on your network.
5. From that browser page, the other person can:
   - Stream/download every shared file directly with zero RAM buffering.
   - Click **Choose Files to Send** to upload files right back into your Desktop `Downloads/Anything` folder.
   - Send quick text snippets or links straight into your Desktop **Clipboard Inbox**.

---

## 4. Sending to Anyone From Anywhere (Across Different Networks / Internet)

To connect devices across separate home Wi-Fi networks, mobile 4G/5G cellular data, and strict NATs:

### Option A: Encrypted Relay + Signaling Short Codes (Desktop ↔ Desktop / Android / CLI)
1. Start (or host on any VPS/Cloud VM) the included signaling & relay servers behind TLS (`wss://` recommended in production, or `ws://` for testing):
   ```powershell
   # Signaling server (default 0.0.0.0:48723, override via ANYTHING_SIGNALING_BIND)
   .\releases\windows\anything-signaling.exe

   # Encrypted-tunnel relay server (default 0.0.0.0:48722, override via ANYTHING_RELAY_BIND)
   .\releases\windows\anything-relay.exe
   ```
2. On **both** sender and receiver apps (Desktop **Settings** or Android **Settings**):
   - Set **Remote Relay WebSocket URL** (e.g., `wss://relay.yourdomain.com` or `ws://<server-ip>:48722`).
   - Set **Signaling WebSocket URL** (e.g., `wss://signal.yourdomain.com` or `ws://<server-ip>:48723`).
   - Click **Save & Apply Settings**. Both apps immediately register a persistent encrypted **Relay Inbox** (`device:<device_id>`).
3. Receiver clicks **Receive** (or **Create Remote Share**): the app generates a short code (e.g., `ANY-7K4M-9P2Q`) and registers its temporary public handshake + relay room with the Signaling Server.
4. Sender opens **Connect / Pair**, enters the short code `ANY-7K4M-9P2Q`, pairs, and sends files as normal. **The relay server only forwards opaque ChaCha20-Poly1305 ciphertext — it cannot inspect keys or file bytes.**

### Option B: Anywhere Browser-to-Browser WebRTC (`apps/web`)
1. Host [`releases/web/`](releases/web/) on any static web server (HTTPS/localhost) and run `anything-signaling.exe`.
2. Open **Anything Web** in Browser A, verify the Signaling WebSocket URL, expand **Optional TURN Relay** if behind strict corporate/carrier NATs, and click **Join Room**.
3. Click **Copy Share URL** (copies `https://your-host/?room=ANY-...&sig=wss://...`) or scan the generated QR code on Browser B (auto-joins the room automatically).
4. Drop files or folders — browser peers negotiate a DTLS-encrypted WebRTC DataChannel directly (`STUN` / `TURN`) and verify chunks via SHA-256 before presenting **Save** links.

---

## 5. Using Anything CLI (`anything-cli.exe`)

Environment variables:
- `ANYTHING_DATA_DIR`: Override state directory (config, keys, history, trust store)
- `ANYTHING_PORT`: Override TCP listen port (default `48720`)

Commands:
```powershell
# 1. Run headless listener, mDNS/UDP discovery, and interactive receive prompt ('y'/'n')
anything-cli.exe daemon

# 2. Print ephemeral QR pairing URI and short code, then exit
anything-cli.exe pair-uri

# 3. Pair via QR URI or signaling short code and stream files or folders
anything-cli.exe send "ANY-1234-5678" "C:\path\to\file_or_folder"

# 4. Output sanitized runtime network & engine diagnostics JSON
anything-cli.exe diagnostics
```

---

## 6. Device Trust, Auto-Accept & Clipboard Controls

- **Key-Pinned Trust:** Pairing or clicking **Trust** pins the peer's **Ed25519** public key (`fingerprint_short`). If a peer claims the same `device_id` with a different key, connections fail immediately (MITM key-mismatch protection).
- **Per-Device Toggles:** On **Devices**, you can enable/disable **Auto-Accept** (when enabled globally and per-peer) and **Revoke** or **Forget** any device at any time.
- **No Unattended Filesystem Browsing:** Remote file browsing is disabled by default (`remote_browse_enabled: false`) and scoped only to explicitly authorized roots.

---

# Part 2 — How Anything Works (Technical Architecture)

```
+---------------------------------------------------------------------------+
|                         Discovery & Pairing Layer                         |
|  mDNS (_anything._tcp) · Subnet UDP Beacon (48721) · QR URI · Short Code  |
+------------------------------------+--------------------------------------+
                                     |
                                     v
+---------------------------------------------------------------------------+
|                      Intelligent Connection Engine                        |
|  Priority: DirectLan -> DirectPeerToPeer -> NatTraversalP2p -> TurnRelay  |
|  Fallback: Persistent Relay Inbox (device:<id>) · OutQueue Backpressure   |
+------------------------------------+--------------------------------------+
                                     |
                                     v
+---------------------------------------------------------------------------+
|                   Authenticated Encrypted Session (ANY1)                  |
|  Ed25519 Identity + X25519 ECDH + HKDF-SHA256 + ChaCha20-Poly1305 AEAD    |
|  64-bit Monotonic Nonces · Single-Use ReplayGuard · Key-Pinned TrustStore |
+------------------------------------+--------------------------------------+
                                     |
                                     v
+---------------------------------------------------------------------------+
|                 Bounded-Memory Streaming Transfer Engine                  |
|  512 KiB Chunks · Single-Pass BLAKE3 · .anything.part Crash Bitset Resume |
|  Receiver ACK Verification · Traversal & Windows Reserved Name Sanitizer  |
+---------------------------------------------------------------------------+
```

## 1. Core Rust Crates & Modules (`crates/`)

| Crate / Service | Responsibility |
|-----------------|----------------|
| [`anything-protocol`](crates/anything-protocol/) | `ANY1` wire framing (`1`-byte control JSON vs zero-base64 `2`-byte binary chunks), `anything://pair` QR URI codec, short code normalizer, and strict path safety validator. |
| [`anything-security`](crates/anything-security/) | Persistent `Ed25519` device identity, `X25519` ephemeral key exchange, `HKDF-SHA256` directional key derivation, `ChaCha20-Poly1305` AEAD encrypted stream (`AsyncRead`/`AsyncWrite`) with monotonic nonces, `SAS` verification code, single-use `PairingTokenManager` replay guard, key-pinned `TrustStore`, and `resolve_safe_destination` symlink/traversal blocker. |
| [`anything-device`](crates/anything-device/) | Unified `DeviceManager` deduplicating peers across mDNS, UDP beacon, QR, manual, and signaling endpoints, APIPA filtering (`169.254.*`), and smart LAN endpoint ranking. |
| [`anything-discovery`](crates/anything-discovery/) | Cross-platform `mdns-sd` (`_anything._tcp.local.`) advertiser/browser + per-interface subnet-directed UDP broadcast beacons (`48721`) with virtual-adapter deprioritization (Hyper-V/WSL/Docker/VPN). |
| [`anything-transport`](crates/anything-transport/) | Ranked connection engine (`DirectLan` → `DirectPeerToPeer` → `NatTraversalP2p` → `TurnRelay`), automatic `ws://`/`wss://` (`rustls-tls-native-roots`) `RelayClient` with async `OutQueue` + `Waker` backpressure (`RelayTunnelStream`), and `SignalingClient`. |
| [`anything-transfer`](crates/anything-transfer/) | Async bounded-memory streaming chunk engine (`512 KiB` default chunks), recursive folder tree sender, single-pass `BLAKE3` per-chunk + whole-file verification, explicit receiver completion ACKs, pause/resume/cancel control watches, priority scheduling, and `.anything.part` + atomic verified-chunk bitset recovery. |
| [`anything-core`](crates/anything-core/) | Central 17-module `AnythingNode` coordinator: ephemeral bind fallback (`0.0.0.0:0` when `:48720` is busy), persistent Relay Inbox listener, `WebPortalServer` HTTP bridge, permission-gated clipboard sharing, persistent JSON history, notifications, diagnostics, live settings reload, and Windows startup toggle. |
| [`anything-ffi`](crates/anything-ffi/) | C-ABI bindings exporting device identity, pairing URI parsing, and path sanitization for iOS/macOS Swift or native callers. |
| [`services/signaling`](services/signaling/) | Rate-limited WebSocket signaling server supporting WebRTC SDP/ICE room brokering and TTL short-code (`ANY-XXXX-XXXX`) rendezvous. |
| [`services/relay`](services/relay/) | Rate-limited WebSocket room relay piping opaque AEAD frames between initiator and responder with stale-role replacement. |

---

## 2. Wire Protocol & Security Guarantees

1. **Authenticated Handshake:**
   - Initiator sends ephemeral `X25519` public key, `Ed25519` long-term public key, signature, and optional single-use pairing token secret HMAC proof (`PairingTokenManager`).
   - Responder verifies either a valid unconsumed pairing token **or** an already-pinned entry in `TrustStore`.
   - Diagnostic pings without pairing consume **zero** pairing tokens (`PairingTokenManager` stays intact until an authorized transfer/pair).
   - Both sides derive distinct client→server and server→client `ChaCha20-Poly1305` keys + a matching **6-digit SAS code** using `HKDF-SHA256`.
2. **Crash-Safe Resumable Transfers:**
   - Incoming transfers stage bytes inside `.anything.part` alongside an atomic bitset recording each verified `BLAKE3` chunk.
   - On reconnect after Wi-Fi drop, app restart, or pause/resume, the receiver exchanges a `ResumeQuery`/`ResumeBitmap` so only missing or unverified chunks are retransmitted.
   - Before marking a transfer complete on the sender side, the engine awaits explicit receiver whole-file verification (`TransferComplete` / `ErrorNotice`).
3. **Filesystem & Path Safety:**
   - Incoming relative paths reject empty strings, `..` traversal, leading `/` or `\`, Windows drive prefixes (`C:\`), UNC prefixes (`\\`), control characters, symlinks escaping the target download root, and Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`).
   - Conflicts automatically resolve via `Rename`, `Overwrite`, or `Skip` policy.

---

## 3. Platform Implementation & Code Signing Notes

- **Windows Desktop & Binaries:** `apps/desktop` embeds the React/Vite UI into `anything-desktop.exe` using Tauri 2 (`custom-protocol`), sets PE metadata (`publisher` & `copyright: Yaswanth.B`) plus updated `.ico`/`.png` application icons, and signs binaries via Authenticode (`CN=Yaswanth.B, O=Anything`).
  - *Self-signed certificate note:* Because no paid third-party Certificate Authority was purchased, the Windows Authenticode signature uses a locally generated developer code-signing certificate for `CN=Yaswanth.B`. Windows SmartScreen / Explorer shows publisher `Yaswanth.B` once its public `.cer` is trusted locally, or flags it as an unverified/self-signed publisher until trusted or signed by a CA-issued certificate.
- **Android Native App:** Built with Kotlin, Jetpack Compose, OkHttp (`ws://`/`wss://`), BouncyCastle `bcprov-jdk18on` (wire-identical Ed25519/X25519/ChaCha20-Poly1305/BLAKE3 with Rust), sequential `NsdManager` + subnet UDP broadcast, CameraX + strided/rotation-tolerant ZXing QR scanning, SAF single-offer direct-URI streaming, Foreground Service (`dataSync`), and Scoped Storage `MediaStore.Downloads`. Signed via release APK certificate `CN=Yaswanth.B, OU=Anything, O=Yaswanth.B`.
- **Web Browser App:** Uses browser `RTCPeerConnection` (DTLS-SRTP WebRTC DataChannels) with polite/impolite offer-glare resolution, File System / Blob streaming, SHA-256 per-file verification, URL `?room=&sig=` auto-join, and optional TURN server configuration.
- **macOS & iOS (`apps/desktop` & `apps/ios`):** Cross-platform `AnythingKit` (`CryptoKit` + `Network.framework` Bonjour `_anything._tcp`) and Tauri macOS configuration are maintained cleanly in-repo and built on Apple runners via [`.github/workflows/release.yml`](.github/workflows/release.yml).

---

## 4. Building & Running Verification From Source

```powershell
# 1. Build frontend packages & web/desktop Vite bundles
npm install
npm run typecheck
npm run test
npm run build

# 2. Run Rust unit + end-to-end tests (LAN, relay streaming, browser portal, security)
cargo test --workspace --no-fail-fast

# 3. Build standalone Windows desktop, CLI, relay, and signaling release binaries
cargo build --release --features custom-protocol --manifest-path apps/desktop/src-tauri/Cargo.toml
cargo build --release -p anything-core -p anything-signaling -p anything-relay

# 4. Run Android unit tests and assemble signed APK
cd apps/android
gradle testDebugUnitTest assembleDebug assembleRelease
```

---

*Anything v0.1.0 — Created & signed by **Yaswanth.B**. Privacy-first, open-source universal sharing.*
