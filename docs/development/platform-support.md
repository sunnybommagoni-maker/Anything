# Platform Support & Honest Limitations

Anything follows a phased cross-platform strategy. No feature is faked: where an OS or browser restricts a capability, Anything documents the constraint and activates an appropriate fallback.

## Support Matrix

| Platform | Status | Local Discovery | Direct LAN Transfer | QR / Code Pairing | WebRTC / Relay Fallback | Notes |
|----------|--------|-----------------|---------------------|-------------------|-------------------------|-------|
| **Windows Desktop** (Phase 1) | Primary / Built & Tested | mDNS + UDP Beacon | TCP + AEAD | Generate & Manual/Paste | Optional Relay | Tauri 2 + React + Rust `anything-core` |
| **Android** (Phase 1) | Built & Unit-Tested | `NsdManager` + UDP | TCP + AEAD | CameraX/ZXing Scan + Generate | Optional Relay | Kotlin + Compose; SAF picker, Share Sheet, Foreground Service |
| **Web Receiver / Sender** (Phase 3) | Built & Tested | Unavailable (Browser Sandbox) | WebRTC Host ICE | QR Scan/Display + Short Code | WebSocket Signaling + WebRTC/Relay | Uses File System Access API / Blob downloads |
| **Linux Desktop** (Phase 2) | Architecture Ready | mDNS + UDP Beacon | TCP + AEAD | Generate & Manual | Optional Relay | Shares `apps/desktop` Tauri 2 + Rust crates; native package build requires Linux CI |
| **macOS Desktop** (Phase 2) | Architecture Ready | mDNS + UDP Beacon | TCP + AEAD | Generate & Manual | Optional Relay | Shares `apps/desktop` Tauri 2 + Rust crates; `.dmg` build requires macOS CI |
| **iOS** (Phase 3) | Documented / Web Bridge Ready | Bonjour (planned) | Web Receiver / `anything-ffi` | QR via Web Receiver today | WebRTC via Safari/Web App | Native SwiftUI shell requires Xcode on macOS; `crates/anything-ffi` provides C-ABI + Web Receiver works today |

## Detailed Platform Limitations

1. **Web Browsers (`apps/web`)**:
   - Browsers cannot send raw mDNS multicast packets or open raw TCP listening sockets due to the Web Security Sandbox.
   - **Solution**: Web peers pair via QR code or short pairing code through `services/signaling`, negotiate an end-to-end encrypted WebRTC `RTCDataChannel` (falling back to relay when NAT restricts direct ICE), and stream files using `File`/`Blob` or the File System Access API (`showSaveFilePicker`). Folder upload works via `<input webkitdirectory>` and drag-and-drop directory entries where supported by the browser.
2. **Android Background Restrictions (API 26–35+)**:
   - Android restricts background network sockets and background starts.
   - **Solution**: Long-running transfers execute inside `TransferForegroundService` (`FOREGROUND_SERVICE_TYPE_DATA_SYNC`) with persistent notification progress, and runtime permission prompts explain `NEARBY_WIFI_DEVICES`, `POST_NOTIFICATIONS`, and `CAMERA` cleanly.
   - Wi-Fi Direct / BLE discovery requires additional OEM-sensitive permissions and is treated as an optional enhancement alongside standard Wi-Fi LAN `NsdManager` + QR pairing so devices always connect reliably.
3. **iOS**:
   - Native SwiftUI/NetworkExtension apps cannot be compiled on Windows hosts.
   - **Solution**: `crates/anything-ffi` exposes the C-ABI surface for future Swift bindings, while iPhone/iPad users can immediately send and receive files with Windows, Android, Linux, and macOS via `apps/web` (Safari WebRTC + QR pairing).
