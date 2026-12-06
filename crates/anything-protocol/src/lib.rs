//! Wire protocol types, binary framing, QR pairing URI codecs, and
//! path safety validation for the Anything universal sharing ecosystem.

pub mod framing;
pub mod messages;
pub mod pairing;
pub mod path_safety;

pub use framing::{
    decode_wire_packet, encode_chunk_packet, encode_control_packet, ChunkFrame, WirePacket,
    FRAME_KIND_CHUNK, FRAME_KIND_CONTROL, MAX_FRAME_SIZE,
};
pub use messages::{
    ConflictPolicy, ControlMessage, DeviceAnnouncement, DeviceCapabilities, HandshakeRejectReason,
    Platform, ResumeItemState, TransferItemMeta,
};
pub use pairing::{
    format_short_code, normalize_short_code, parse_pairing_uri, render_pairing_uri, PairingPayload,
};
pub use path_safety::{is_reserved_windows_name, sanitize_relative_path};

/// Current wire protocol version.
pub const PROTOCOL_VERSION: u16 = 1;

/// Default TCP port for encrypted Anything sessions.
pub const DEFAULT_LISTEN_PORT: u16 = 48720;

/// Default UDP port for local LAN fallback discovery beacons.
pub const DEFAULT_DISCOVERY_UDP_PORT: u16 = 48721;

/// mDNS service type advertised on local networks.
pub const MDNS_SERVICE_TYPE: &str = "_anything._tcp.local.";

/// Default streaming chunk size (512 KiB).
pub const DEFAULT_CHUNK_SIZE: usize = 512 * 1024;

/// Minimum allowed chunk size (64 KiB).
pub const MIN_CHUNK_SIZE: usize = 64 * 1024;

/// Maximum allowed chunk size (2 MiB).
pub const MAX_CHUNK_SIZE: usize = 2 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("unsupported protocol version {0}")]
    UnsupportedVersion(u16),

    #[error("frame exceeds max size limit ({size} > {max})")]
    FrameTooLarge { size: usize, max: usize },

    #[error("malformed frame: {0}")]
    MalformedFrame(String),

    #[error("invalid pairing URI or code: {0}")]
    InvalidPairing(String),

    #[error("unsafe path rejected: {0}")]
    UnsafePath(String),

    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),
}
