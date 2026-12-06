//! Intelligent connection engine, multi-tier fallback (`DirectLan` -> `DirectPeerToPeer`
//! -> `NatTraversalP2p` -> `TurnRelay`), network interface watcher, and relay client.

pub mod connection;
pub mod net_adapter;
pub mod relay_client;
pub mod signaling_client;

pub use connection::{
    ConnectionCandidate, ConnectionDiagnostics, ConnectionManager, ConnectionTier, EstablishedLink,
    TransportStream,
};
pub use net_adapter::{NetworkAdapter, NetworkInterfaceSnapshot};
pub use relay_client::{RelayClient, RelayTunnelStream};
pub use signaling_client::SignalingClient;

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("security error: {0}")]
    Security(#[from] anything_security::SecurityError),

    #[error("protocol error: {0}")]
    Protocol(#[from] anything_protocol::ProtocolError),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("all connection candidates failed: {0}")]
    AllCandidatesFailed(String),

    #[error("relay error: {0}")]
    Relay(String),

    #[error("connection canceled")]
    Canceled,

    #[error("connection timed out")]
    Timeout,
}
