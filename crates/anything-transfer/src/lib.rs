//! Streaming chunked transfer engine, bounded-memory BLAKE3 verification,
//! priority queue, pause/resume/cancel/retry controls, and crash-safe checkpoint recovery.

pub mod engine;
pub mod queue;
pub mod recovery;

pub use engine::{
    adaptive_chunk_size, inspect_offer_paths, prepare_offer_items, receive_transfer_session,
    receive_transfer_with_offer, send_transfer_session, PreparedOffer, PreparedSourceItem,
    TransferControlSignal, TransferEvent, TransferOutcome, TransferProgress, TransferRole,
};
pub use queue::{
    QueuedTransfer, TransferPriority, TransferQueue, TransferState,
};
pub use recovery::{TransferCheckpoint, TransferRecoveryStore, VerifiedChunkBitset};

#[derive(Debug, thiserror::Error)]
pub enum TransferError {
    #[error("protocol error: {0}")]
    Protocol(#[from] anything_protocol::ProtocolError),

    #[error("security error: {0}")]
    Security(#[from] anything_security::SecurityError),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("transfer rejected by peer: {0}")]
    Rejected(String),

    #[error("transfer paused")]
    Paused,

    #[error("transfer canceled: {0}")]
    Canceled(String),

    #[error("insufficient disk space: needed {needed} bytes, available {available} bytes")]
    InsufficientSpace { needed: u64, available: u64 },

    #[error("integrity verification failed: {0}")]
    IntegrityFailed(String),

    #[error("unexpected protocol state: {0}")]
    ProtocolState(String),

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}
