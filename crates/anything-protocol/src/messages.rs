use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Supported operating systems / environments in the Anything ecosystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Windows,
    Android,
    Linux,
    MacOs,
    Ios,
    Web,
    Unknown,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "android") {
            Platform::Android
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(target_os = "ios") {
            Platform::Ios
        } else {
            Platform::Unknown
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Platform::Windows => "windows",
            Platform::Android => "android",
            Platform::Linux => "linux",
            Platform::MacOs => "macos",
            Platform::Ios => "ios",
            Platform::Web => "web",
            Platform::Unknown => "unknown",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "windows" => Platform::Windows,
            "android" => Platform::Android,
            "linux" => Platform::Linux,
            "macos" | "darwin" => Platform::MacOs,
            "ios" => Platform::Ios,
            "web" | "browser" => Platform::Web,
            _ => Platform::Unknown,
        }
    }
}

/// Capabilities advertised during discovery and handshake.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCapabilities {
    pub direct_tcp: bool,
    pub encrypted_aead: bool,
    pub chunk_resume: bool,
    pub folder_transfer: bool,
    pub clipboard_share: bool,
    pub webrtc: bool,
    pub relay: bool,
}

impl Default for DeviceCapabilities {
    fn default() -> Self {
        Self {
            direct_tcp: true,
            encrypted_aead: true,
            chunk_resume: true,
            folder_transfer: true,
            clipboard_share: true,
            webrtc: false,
            relay: true,
        }
    }
}

/// Public, privacy-minimized metadata announced on local networks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceAnnouncement {
    pub protocol_version: u16,
    pub device_id: String,
    pub display_name: String,
    pub platform: Platform,
    pub listen_port: u16,
    pub fingerprint_short: String,
    pub capabilities: DeviceCapabilities,
}

/// Filename conflict policy when receiving into an existing directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    #[default]
    Rename,
    Overwrite,
    Skip,
}

/// Metadata describing one file in a transfer offer (single, multi-file, or folder item).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferItemMeta {
    pub item_index: u32,
    pub relative_path: String,
    pub size_bytes: u64,
    pub chunk_size: u32,
    pub chunk_count: u64,
    pub blake3_hex: String,
    pub mime_type: String,
    pub modified_unix_ms: i64,
}

/// Per-item verified chunk bitset encoded as base64 bytes (LSB-first per byte) for compact resume negotiation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeItemState {
    pub item_index: u32,
    pub verified_chunks_bitset_b64: String,
    pub verified_bytes: u64,
    pub completed: bool,
}

/// Reasons a handshake can be rejected cleanly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandshakeRejectReason {
    UnsupportedVersion,
    InvalidPairingToken,
    ExpiredPairingToken,
    SignatureVerificationFailed,
    UnauthorizedPeer,
    SessionExpired,
    ProtocolError(String),
}

/// Application-layer control envelopes exchanged inside an encrypted session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlMessage {
    TransferOffer {
        transfer_id: Uuid,
        sender_device_id: String,
        sender_name: String,
        items: Vec<TransferItemMeta>,
        total_bytes: u64,
        requires_acceptance: bool,
        conflict_policy: ConflictPolicy,
    },
    TransferAccept {
        transfer_id: Uuid,
        resume_items: Vec<ResumeItemState>,
    },
    TransferReject {
        transfer_id: Uuid,
        reason: String,
    },
    ResumeQuery {
        transfer_id: Uuid,
    },
    ResumeBitmap {
        transfer_id: Uuid,
        items: Vec<ResumeItemState>,
    },
    ChunkAck {
        transfer_id: Uuid,
        item_index: u32,
        chunk_index: u64,
        verified: bool,
    },
    ItemComplete {
        transfer_id: Uuid,
        item_index: u32,
        file_blake3_hex: String,
    },
    TransferComplete {
        transfer_id: Uuid,
    },
    TransferPause {
        transfer_id: Uuid,
    },
    TransferCancel {
        transfer_id: Uuid,
        reason: String,
    },
    ClipboardPush {
        clip_id: Uuid,
        content_type: String,
        text: String,
        source_device_name: String,
        timestamp_ms: i64,
    },
    ClipboardAck {
        clip_id: Uuid,
        accepted: bool,
        reason: Option<String>,
    },
    DiagnosticPing {
        seq: u64,
        sent_at_ms: i64,
    },
    DiagnosticPong {
        seq: u64,
        sent_at_ms: i64,
        responder_rx_ms: i64,
    },
    ErrorNotice {
        code: String,
        message: String,
    },
}
