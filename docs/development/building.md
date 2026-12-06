# Building Anything

## Prerequisites

- **Rust**: `rustc` / `cargo` 1.85+ (tested on Rust 1.98.1)
- **Node.js**: Node 20+ / npm 10+ (tested on Node v24.13.0 / npm 11.6.2)
- **Desktop (Tauri 2)**:
  - Windows: Microsoft Visual Studio C++ Build Tools + Edge WebView2
  - Linux: `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`
  - macOS: Xcode Command Line Tools
- **Android**: JDK 17/21 + Android SDK (API 35) + Gradle 8.10.2+

## 1. Core Rust Workspace, CLI, Signaling & Relay

```bash
cargo test --workspace
cargo build --release -p anything-core --bin anything-cli
cargo build --release -p anything-signaling -p anything-relay
```

Run the optional services (not required for local LAN transfers):

```bash
cargo run -p anything-signaling
cargo run -p anything-relay
```

## 2. Frontend Shared Packages, Desktop App & Web App

```bash
npm install
npm run typecheck
npm run test
npm run build
```

Run or build the Tauri 2 Desktop application:

```bash
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml
# With Tauri CLI installed:
cd apps/desktop && npx @tauri-apps/cli dev
```

Run the Web Receiver & Sender (`apps/web`):

```bash
npm --workspace @anything/web run dev
```

## 3. Native Android Application (`apps/android`)

Set `ANDROID_HOME` to your Android SDK directory (or configure `apps/android/local.properties`), then run:

```bash
cd apps/android
gradle testDebugUnitTest
gradle assembleDebug
```
