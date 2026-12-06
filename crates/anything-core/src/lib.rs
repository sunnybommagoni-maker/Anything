//! Core orchestrator uniting all 17 Anything modules into one platform-independent engine.

pub mod clipboard;
pub mod config;
pub mod diagnostics;
pub mod extensions;
pub mod fs_adapter;
pub mod history;
pub mod nat_upnp;
pub mod node;
pub mod notifications;
pub mod platform;
pub mod web_portal;

pub use clipboard::{ClipboardEntry, ClipboardSharing};
pub use config::{AnythingConfig, ThemePreference};
pub use diagnostics::{DiagnosticsSnapshot, DiagnosticsSystem};
pub use extensions::{FolderSyncPlanner, RemoteBrowseGate};
pub use fs_adapter::FileSystemAdapter;
pub use history::{HistoryStatus, TransferHistory, TransferHistoryEntry};
pub use node::{
    allow_windows_firewall, check_windows_firewall, AnythingNode, CoreEvent, FirewallStatus,
    IdentitySummary, IncomingTransferRequest, RemoteShareInfo,
};
pub use notifications::{AppNotification, NotificationKind, NotificationManager};
pub use platform::{PlatformAdapter, PlatformCapabilitiesSummary};
pub use web_portal::{BrowserShareFileInfo, BrowserShareSummary, WebPortalServer};

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("protocol error: {0}")]
    Protocol(#[from] anything_protocol::ProtocolError),

    #[error("security error: {0}")]
    Security(#[from] anything_security::SecurityError),

    #[error("discovery error: {0}")]
    Discovery(#[from] anything_discovery::DiscoveryError),

    #[error("transport error: {0}")]
    Transport(#[from] anything_transport::TransportError),

    #[error("transfer error: {0}")]
    Transfer(#[from] anything_transfer::TransferError),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("device not found: {0}")]
    DeviceNotFound(String),

    #[error("transfer not found: {0}")]
    TransferNotFound(String),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
}
