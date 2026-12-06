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

### Desktop (`anything-desktop.exe`) ↔ Android (`anything-android-signed.apk`) or Desktop
1. Open **Anything** on both devices (make sure both are on the same Wi-Fi, or hotspot).
2. **Important on Windows first launch:** If a yellow banner appears at the top saying **Windows Firewall may block phone-to-laptop sending & Browser Links**, click **Fix Firewall Now** and approve the Windows UAC prompt. That lets your Android phone send files *to* your laptop AND open Desktop Browser Links on ports `48720`/`48724`.
3. Within 1–3 seconds, nearby devices appear under **Nearby Devices** via mDNS (with multi-IP subnet matching) and per-interface UDP broadcast (`48721`). Click **Refresh** if you just joined Wi-Fi, or **Connect by Code / IP** if multicast is restricted.
4. To send: click **Send** (or drag files/folders onto the drop box), choose files/folders, pick destination device(s), and click **Start Transfer**.
5. To receive: click **Accept & Save** on the automatic **Incoming Transfer Request** popup (Desktop opens **Receive**, Android pops up a direct confirmation dialog).
6. Saved files go to `Downloads/Anything` by default (customizable in Desktop **Settings → Identity & Storage**; on Android via `MediaStore` Scoped Storage).

### Android (`anything-android-signed.apk`) → Laptop or Phone
- **From inside Anything:** Tap **Send**, tap **Pick Files** or **Pick Folder**, select your Laptop or phone, and tap **Start Encrypted Transfer**.
- **From Android Share Sheet (any app):** In Photos, Files, WhatsApp, or Chrome, tap **Share → Send with Anything** (`ShareReceiverActivity` supports single files, multiple files, and shared text).
- **Live speed & one-tap receive:** **Transfers** displays live MB/s progress, and incoming offers pop up immediately for **Accept & Save** / **Decline**.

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

Desktop includes an embedded streaming HTTP portal (`WebPortalServer`, default port `48724`, with `512 KiB` streaming buffers, CORS support, and HTTP `Range` requests for video seeking/resuming) so **any device with a web browser can download or upload files directly**:

1. Make sure Windows Firewall inbound access is allowed (click **Fix Firewall Now** if prompted in the yellow top banner).
2. On **Desktop**, open **Send** (select files, then click **Browser Link**) OR open **Receive → Receive from Any Browser**.
3. Desktop displays a **scannable QR Code** for the Browser Link plus a **Network Address dropdown** if your laptop has multiple network adapters (for example Ethernet + Wi-Fi — pick another link in the dropdown if the first IP isn't on the same Wi-Fi subnet as your phone).
4. Scan the QR code with iPhone Camera / Android Camera or copy the link into Safari/Chrome to:
   - Download shared files directly at full LAN speed.
   - Upload files right back into your Desktop `Downloads/Anything` folder.
   - Send quick text snippets or links straight into Desktop.

---

## 4. Sending to Anyone From Anywhere (Across Different Networks / Internet)

To connect devices across separate home Wi-Fi networks or mobile 4G/5G cellular data:

### Option A: 1-Click UPnP & Personal Long-Distance Server (Zero Cloud Cost)
1. In **Desktop Settings**:
   - **Auto-Forward Router Port (UPnP)** is enabled by default and automatically attempts to map ports on UPnP-compatible routers while filtering out RFC1918 and CGNAT (`100.64.0.0/10`) addresses.
   - Enable **Host Long-Distance Relay Server on This PC** to start the built-in relay (`:48722`) and code server (`:48723`) right inside Anything without launching extra `.exe` files, then copy your **Personal Relay URL** and **Code URL** (`ws://<WAN-IP>:48722` / `:48723`).
2. Or deploy [`anything-signaling.exe`](releases/windows/anything-signaling.exe) and [`anything-relay.exe`](releases/windows/anything-relay.exe) on any public VPS behind TLS (`wss://`).
3. On **both** sender and receiver apps (Desktop **Settings** or Android **Settings**):
   - Paste the **Remote Relay Server URL** (`wss://...` or `ws://...`) and **Remote Code Server URL**.
   - Click **Test Remote Connection** / **Test Connection** to verify both servers are reachable immediately, then **Save & Apply Settings**.
4. Receiver opens **Receive** (generates `ANY-XXXX-XXXX`), and Sender pastes that short code or scans the QR in **Connect** to pair and stream end-to-end encrypted chunks (`ChaCha20-Poly1305` — relays never see keys or file contents).

### Option B: Browser-to-Browser WebRTC (`apps/web` / `releases/web/`)
1. **Direct Code (No Server Needed):** Open `releases/web/` (or hosted static page) in two browsers anywhere:
   - Starter clicks **1. Create Offer Code** (`ANYWEB1:...`) and sends it to the other person (WhatsApp/chat/email).
   - Receiver chooses **Direct Code**, pastes the Offer Code, clicks **Create Answer**, and sends back the Answer Code.
   - Starter pastes the Answer Code and clicks **Connect** -> encrypted WebRTC P2P DataChannel opens with **zero signaling server required**.
2. **Room Server Mode:** Switch to **Room Server**, set a Signaling URL (plus optional TURN server under strict carrier NATs), click **Join Room**, and share the `?room=&sig=` link or QR code.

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
|  1-2 MiB Chunks · Single-Pass BLAKE3 · .anything.part Crash Bitset Resume  |
|  Receiver ACK Verification · Traversal & Windows Reserved Name Sanitizer  |
+---------------------------------------------------------------------------+
```

## 1. Core Rust Crates & Modules (`crates/`)

| Crate / Service | Responsibility |
|-----------------|----------------|
| [`anything-protocol`](crates/anything-protocol/) | `ANY1` wire framing (`1`-byte control JSON vs zero-base64 `2`-byte binary chunks), `anything://pair` QR URI codec, short code normalizer, and strict path safety validator. |
| [`anything-security`](crates/anything-security/) | Persistent `Ed25519` device identity, `X25519` ephemeral key exchange, `HKDF-SHA256` directional key derivation, `ChaCha20-Poly1305` AEAD encrypted stream (`AsyncRead`/`AsyncWrite`) with monotonic nonces, `SAS` verification code, single-use `PairingTokenManager` replay guard, key-pinned `TrustStore`, and `resolve_safe_destination` symlink/traversal blocker. |
| [`anything-device`](crates/anything-device/) | Unified `DeviceManager` deduplicating peers across mDNS, UDP beacon, QR, manual, and signaling endpoints, APIPA filtering (`169.254.*`), and smart LAN endpoint ranking. |
| [`anything-discovery`](crates/anything-discovery/) | Cross-platform `mdns-sd` (`_anything._tcp.local.` publishing full `"ips"` TXT lists) + per-interface subnet-directed UDP broadcast beacons (`48721`) with virtual-adapter deprioritization. |
| [`anything-transport`](crates/anything-transport/) | Ranked connection engine (`DirectLan` → `DirectPeerToPeer` → `NatTraversalP2p` → `TurnRelay`), automatic `ws://`/`wss://` (`rustls-tls-native-roots`) `RelayClient` with 256-slot async `OutQueue` + 15s keepalives, and `SignalingClient`. |
| [`anything-transfer`](crates/anything-transfer/) | Async bounded-memory streaming chunk engine (coalesced AEAD frames, adaptive up to `2 MiB` chunks, batched checkpoints), recursive folder sender, single-pass `BLAKE3`, pause/resume/cancel, and `.anything.part` recovery. |
| [`anything-core`](crates/anything-core/) | Central 17-module `AnythingNode` coordinator: ephemeral bind fallback, UPnP-IGD port mapper (`nat_upnp`), optional in-process Relay/Signaling host, Windows Firewall helper, persistent Relay Inbox, `WebPortalServer` (`512 KiB` streaming + HTTP `Range`), and clipboard/history/diagnostics. |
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
