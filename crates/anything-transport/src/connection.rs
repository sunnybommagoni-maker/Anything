use std::net::IpAddr;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use anything_device::{DeviceManager, DeviceRecord, DeviceStatus};
use anything_security::{
    client_handshake, DeviceIdentity, EncryptedSession, HandshakeConfig, TrustStore,
};

use crate::relay_client::RelayTunnelStream;
use crate::{RelayClient, TransportError};

/// Ordered connection priority tiers matching the Anything architecture specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionTier {
    DirectLan = 1,
    DirectPeerToPeer = 2,
    NatTraversalP2p = 3,
    TurnRelay = 4,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionCandidate {
    pub tier: ConnectionTier,
    pub target: String,
    pub relay_room_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateAttemptLog {
    pub tier: ConnectionTier,
    pub target: String,
    pub succeeded: bool,
    pub latency_ms: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionDiagnostics {
    pub peer_device_id: String,
    pub active_tier: ConnectionTier,
    pub active_target: String,
    pub rtt_ms: u32,
    pub attempts: Vec<CandidateAttemptLog>,
}

/// Unified underlying async transport stream (Direct TCP or Relay tunnel).
pub enum TransportStream {
    DirectTcp(TcpStream),
    Relay(RelayTunnelStream),
}

impl AsyncRead for TransportStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            TransportStream::DirectTcp(s) => Pin::new(s).poll_read(cx, buf),
            TransportStream::Relay(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for TransportStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            TransportStream::DirectTcp(s) => Pin::new(s).poll_write(cx, buf),
            TransportStream::Relay(s) => Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            TransportStream::DirectTcp(s) => Pin::new(s).poll_flush(cx),
            TransportStream::Relay(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            TransportStream::DirectTcp(s) => Pin::new(s).poll_shutdown(cx),
            TransportStream::Relay(s) => Pin::new(s).poll_shutdown(cx),
        }
    }
}

pub struct EstablishedLink {
    pub session: EncryptedSession<TransportStream>,
    pub diagnostics: ConnectionDiagnostics,
}

#[derive(Clone)]
pub struct ConnectionManager {
    identity: DeviceIdentity,
    trust_store: TrustStore,
    device_manager: DeviceManager,
    relay_client: RelayClient,
    connect_timeout: Duration,
}

impl ConnectionManager {
    pub fn new(
        identity: DeviceIdentity,
        trust_store: TrustStore,
        device_manager: DeviceManager,
    ) -> Self {
        Self {
            identity,
            trust_store,
            device_manager,
            relay_client: RelayClient::new(),
            connect_timeout: Duration::from_secs(3),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// Builds ranked candidates from a [`DeviceRecord`] in strict priority order:
    /// DirectLan -> DirectPeerToPeer -> NatTraversalP2p -> TurnRelay.
    pub fn rank_candidates(&self, device: &DeviceRecord, relay_room: Option<String>) -> Vec<ConnectionCandidate> {
        let mut candidates = Vec::new();
        for ep in &device.endpoints {
            let tier = classify_addr_tier(&ep.addr);
            candidates.push(ConnectionCandidate {
                tier,
                target: ep.addr.clone(),
                relay_room_id: None,
            });
        }
        if let Some(relay_url) = &device.relay_url {
            candidates.push(ConnectionCandidate {
                tier: ConnectionTier::TurnRelay,
                target: relay_url.clone(),
                relay_room_id: relay_room.or_else(|| Some(format!("device:{}", device.device_id))),
            });
        }
        candidates.sort_by_key(|c| c.tier);
        candidates
    }

    /// Connects using ranked candidates, falling back automatically until a secure
    /// authenticated session succeeds or all tiers are exhausted.
    pub async fn connect_device(
        &self,
        device: &DeviceRecord,
        handshake_cfg: HandshakeConfig,
        relay_room: Option<String>,
        cancel: &CancellationToken,
    ) -> Result<EstablishedLink, TransportError> {
        let candidates = self.rank_candidates(device, relay_room);
        self.connect_candidates(&device.device_id, &candidates, handshake_cfg, cancel)
            .await
    }

    pub async fn connect_candidates(
        &self,
        peer_device_id: &str,
        candidates: &[ConnectionCandidate],
        handshake_cfg: HandshakeConfig,
        cancel: &CancellationToken,
    ) -> Result<EstablishedLink, TransportError> {
        if candidates.is_empty() {
            return Err(TransportError::AllCandidatesFailed(
                "no connection candidates available".into(),
            ));
        }

        let mut sorted = candidates.to_vec();
        sorted.sort_by_key(|c| c.tier);

        self.device_manager
            .set_status(peer_device_id, DeviceStatus::Connecting, None);

        let mut attempts = Vec::new();
        for cand in sorted {
            if cancel.is_cancelled() {
                self.device_manager.mark_disconnected(peer_device_id);
                return Err(TransportError::Canceled);
            }

            let start = Instant::now();
            let outcome = self.try_candidate(&cand, handshake_cfg.clone()).await;
            let elapsed_ms = start.elapsed().as_millis() as u64;

            match outcome {
                Ok(session) => {
                    attempts.push(CandidateAttemptLog {
                        tier: cand.tier,
                        target: cand.target.clone(),
                        succeeded: true,
                        latency_ms: elapsed_ms,
                        error: None,
                    });
                    let rtt_ms = elapsed_ms.min(u32::MAX as u64) as u32;
                    self.device_manager
                        .set_status(&session.metadata.peer_device_id, DeviceStatus::Connected, Some(rtt_ms));
                    let diagnostics = ConnectionDiagnostics {
                        peer_device_id: session.metadata.peer_device_id.clone(),
                        active_tier: cand.tier,
                        active_target: cand.target,
                        rtt_ms,
                        attempts,
                    };
                    return Ok(EstablishedLink {
                        session,
                        diagnostics,
                    });
                }
                Err(err) => {
                    attempts.push(CandidateAttemptLog {
                        tier: cand.tier,
                        target: cand.target.clone(),
                        succeeded: false,
                        latency_ms: elapsed_ms,
                        error: Some(err.to_string()),
                    });
                }
            }
        }

        self.device_manager.mark_disconnected(peer_device_id);
        let summary = attempts
            .iter()
            .map(|a| format!("{:?}({}) => {}", a.tier, a.target, a.error.as_deref().unwrap_or("err")))
            .collect::<Vec<_>>()
            .join("; ");
        Err(TransportError::AllCandidatesFailed(summary))
    }

    async fn try_candidate(
        &self,
        cand: &ConnectionCandidate,
        handshake_cfg: HandshakeConfig,
    ) -> Result<EncryptedSession<TransportStream>, TransportError> {
        let stream = match cand.tier {
            ConnectionTier::DirectLan
            | ConnectionTier::DirectPeerToPeer
            | ConnectionTier::NatTraversalP2p => {
                let tcp = timeout(self.connect_timeout, TcpStream::connect(&cand.target))
                    .await
                    .map_err(|_| TransportError::Timeout)??;
                let _ = tcp.set_nodelay(true);
                TransportStream::DirectTcp(tcp)
            }
            ConnectionTier::TurnRelay => {
                let room = cand
                    .relay_room_id
                    .as_deref()
                    .unwrap_or("default-room");
                let relay_timeout = self.connect_timeout.max(Duration::from_secs(8));
                let relay_stream = timeout(
                    relay_timeout,
                    self.relay_client.connect_room(&cand.target, room, "initiator"),
                )
                .await
                .map_err(|_| TransportError::Timeout)??;
                TransportStream::Relay(relay_stream)
            }
        };

        let hs_timeout = match cand.tier {
            ConnectionTier::TurnRelay => self.connect_timeout.max(Duration::from_secs(12)),
            _ => self.connect_timeout * 2,
        };
        let session = timeout(
            hs_timeout,
            client_handshake(stream, &self.identity, &self.trust_store, handshake_cfg),
        )
        .await
        .map_err(|_| TransportError::Timeout)??;
        Ok(session)
    }
}

fn classify_addr_tier(addr: &str) -> ConnectionTier {
    let host = addr
        .rsplit_once(':')
        .map(|(h, _)| h.trim_matches(|c| c == '[' || c == ']'))
        .unwrap_or(addr);
    if let Ok(ip) = host.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) if v4.octets()[0] == 100 && (64..=127).contains(&v4.octets()[1]) => {
                ConnectionTier::DirectPeerToPeer
            }
            IpAddr::V4(v4) if v4.is_loopback() || v4.is_private() || v4.is_link_local() => {
                ConnectionTier::DirectLan
            }
            IpAddr::V6(v6) if v6.is_loopback() || v6.is_unicast_link_local() => {
                ConnectionTier::DirectLan
            }
            _ => ConnectionTier::DirectPeerToPeer,
        }
    } else if host.ends_with(".local") {
        ConnectionTier::DirectLan
    } else {
        ConnectionTier::DirectPeerToPeer
    }
}
