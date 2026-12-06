//! Cryptographic identity, ephemeral pairing tokens, replay protection,
//! trust management, X25519+Ed25519 authenticated handshake, ChaCha20-Poly1305
//! session streams, and filesystem path-traversal defense.

pub mod handshake;
pub mod identity;
pub mod pairing;
pub mod path_ops;
pub mod stream;
pub mod trust;

pub use handshake::{
    client_handshake, compute_pairing_proof, server_handshake, HandshakeConfig, HandshakeRole,
    PeerHandshakeInfo,
};
pub use identity::{derive_device_id, derive_fingerprint_hex, derive_short_fingerprint, DeviceIdentity};
pub use pairing::{IssuedPairing, PairingTokenManager};
pub use path_ops::{resolve_safe_destination, ResolvedDestination};
pub use stream::{EncryptedReader, EncryptedSession, EncryptedWriter, SessionMetadata};
pub use trust::{PeerTrustStatus, TrustStore, TrustedDevice};

#[derive(Debug, thiserror::Error)]
pub enum SecurityError {
    #[error("protocol error: {0}")]
    Protocol(#[from] anything_protocol::ProtocolError),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid identity key material: {0}")]
    InvalidKey(String),

    #[error("handshake failed: {0}")]
    HandshakeFailed(String),

    #[error("pairing token invalid, expired, or already used: {0}")]
    InvalidOrExpiredPairing(String),

    #[error("peer key mismatch for device {device_id}: possible impersonation")]
    KeyMismatch { device_id: String },

    #[error("session expired")]
    SessionExpired,

    #[error("aead encryption/decryption failure")]
    AeadFailure,

    #[error("nonce counter overflow or replay detected")]
    ReplayOrNonceOverflow,

    #[error("unsafe path blocked: {0}")]
    UnsafePath(String),

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}
