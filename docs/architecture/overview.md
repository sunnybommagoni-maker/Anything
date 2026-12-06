# Anything — System Architecture

## 1. Design Philosophy

**Anything** separates protocol semantics, cryptographic security, network discovery/transport, transfer execution, and UI presentation into clean, testable layers. Neither the UI nor the optional signaling/relay servers ever own user data or bypass local-first execution.

```
┌─────────────────────────────────────────────────────────────────────────┐
│                           Presentation Layer                            │
│  apps/desktop (Tauri 2 + React)   apps/android (Compose)   apps/web     │
└──────────────────┬──────────────────────────┬──────────────────┬────────┘
                   │ Tauri IPC / Events       │ Protocol / JNI   │ WebRTC
┌──────────────────▼──────────────────────────▼──────────────────▼────────┐
│                       crates/anything-core                              │
│  Orchestrator, ClipboardSharing, TransferHistory, NotificationManager,  │
│  FileSystemAdapter, PlatformAdapter, DiagnosticsSystem, ExtensionHooks  │
└──┬───────────────┬──────────────┬───────────────┬───────────────────────┘
   │               │              │               │
┌──▼──────────┐ ┌──▼───────────┐ ┌▼────────────┐ ┌▼──────────────────────┐
│  discovery  │ │  transport   │ │  transfer   │ │   device & security   │
│ mDNS/DNS-SD │ │ Priority     │ │ Streaming   │ │ Ed25519 Identity      │
│ UDP Beacon  │ │ LAN->P2P->   │ │ Chunked     │ │ X25519 + HKDF-SHA256  │
│ QR & Codes  │ │ NAT->Relay   │ │ BLAKE3      │ │ ChaCha20-Poly1305     │
│ Dedupe/TTL  │ │ Reconnect    │ │ Recovery    │ │ ReplayGuard/TrustStore│
└─────────────┴─┴──────────────┴─┴─────────────┴─┴───────────────────────┘
   ▲                                  ▲
   │                                  │
┌──┴──────────────────────────────────┴───────────────────────────────────┐
│                      crates/anything-protocol                           │
│  Versioned Framing, Handshake Envelopes, Offer/Accept/Chunk/Resume,     │
│  QR Pairing URI Codec, Path Safety Rules, Diagnostics Wire Types        │
└─────────────────────────────────────────────────────────────────────────┘
```

## 2. Core Modules (17 Modules)

| # | Module | Crate / Location | Responsibility |
|---|--------|------------------|----------------|
| 1 | Discovery Engine | `crates/anything-discovery` | mDNS (`_anything._tcp.local.`), UDP beacon fallback, QR/manual endpoints, deduplication, TTL expiry |
| 2 | Connection Manager | `crates/anything-transport` | Candidate ranking (`DirectLan` > `DirectPeerToPeer` > `NatTraversalP2p` > `TurnRelay`), timeouts, fallback, reconnect |
| 3 | Transfer Engine | `crates/anything-transfer` | Streaming chunked file/folder sender & receiver, BLAKE3 verification, bounded memory buffers, speed/ETA |
| 4 | Transfer Queue | `crates/anything-transfer` | Priority queue (`High`, `Normal`, `Low`), bounded concurrency, pause/resume/cancel/retry |
| 5 | Transfer Recovery | `crates/anything-transfer` | Atomic `.anything.part` staging, JSON checkpoint + verified chunk bitmap, resume-from-checkpoint |
| 6 | Device Manager | `crates/anything-device` | Unified view of nearby, paired, connected, and trusted devices keyed by `device_id` |
| 7 | Device Identity | `crates/anything-device` / `anything-security` | Persistent Ed25519 keypair, SHA-256 derived `device_id` and human-readable fingerprint |
| 8 | Pairing System | `crates/anything-security` / `anything-discovery` | Ephemeral QR pairing tokens (`anything://pair?...`), short codes (`ANY-XXXX-XXXX`), expiry & validation |
| 9 | Security Engine | `crates/anything-security` | X25519 + Ed25519 handshake, ChaCha20-Poly1305 AEAD stream, `ReplayGuard`, `TrustStore`, path sanitizer |
| 10 | File System Adapter | `crates/anything-core` | Safe path resolution, recursive folder enumeration (symlink boundary checks), disk space checks, atomic rename |
| 11 | Platform Adapter | `crates/anything-core` | OS metadata, download directories, capabilities, platform limitation descriptors |
| 12 | Networking Adapter | `crates/anything-transport` | Local network interface inspection, interface change detection, socket bind helpers |
| 13 | Clipboard Sharing | `crates/anything-core` | Permission-gated text/link/snippet sharing over authenticated sessions |
| 14 | Transfer History | `crates/anything-core` | Persistent sent/received log with timestamps, sizes, peer identities, hashes, and status |
| 15 | Notification Manager | `crates/anything-core` | Structured alert stream for incoming requests, completed transfers, errors, and native toast bridges |
| 16 | Relay Client | `crates/anything-transport` | Optional signaling + encrypted relay tunnel client (`services/signaling`, `services/relay`) |
| 17 | Diagnostics System | `crates/anything-core` | Non-secret health metrics, RTT probes, active route stats, candidate failure logs |

## 3. Connection Priority & Fallback

1. **Direct Local Network (`DirectLan`)**: TCP + Anything AEAD directly on private LAN/Wi-Fi IPv4/IPv6. Lowest latency, highest throughput, zero cloud involvement.
2. **Direct Peer-to-Peer (`DirectPeerToPeer`)**: Wi-Fi Direct / P2P interface / WebRTC direct host candidate.
3. **NAT Traversal Assisted (`NatTraversalP2p`)**: STUN/ICE peer-reflexive P2P using `services/signaling` for SDP/ICE exchange.
4. **Encrypted Relay (`TurnRelay`)**: Last-resort tunnel through `services/relay`. The relay forwards opaque length-prefixed frames while `anything-security` maintains end-to-end encryption between sender and receiver.

## 4. Planned Future Extension Points (Designed, Not Stubbed as Complete)

- **Folder Synchronization (`FolderSyncPlanner` trait)**: Deterministic Merkle-style diff contract documented in `crates/anything-core/src/extensions.rs`. Not enabled in v1 UI to avoid shipping incomplete sync behavior.
- **Remote File Browsing (`RemoteBrowseGate`)**: Explicitly **disabled by default**; requires explicit per-root opt-in grant and authenticated trusted peer.
- **Developer IPC API**: Local authenticated JSON-RPC / CLI automation contract via `anything-cli`.
