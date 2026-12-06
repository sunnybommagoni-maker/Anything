use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};
use uuid::Uuid;

use anything_device::{DeviceManager, DeviceRecord, DeviceStatus};
use anything_discovery::{local_ipv4_addrs, DiscoveryConfig, DiscoveryEngine, DiscoveryEvent};
use anything_protocol::{
    ControlMessage, DeviceAnnouncement, PairingPayload, Platform, TransferItemMeta, WirePacket,
    PROTOCOL_VERSION,
};
use anything_security::{
    server_handshake, DeviceIdentity, HandshakeConfig, IssuedPairing, PairingTokenManager,
    TrustStore, TrustedDevice,
};
use anything_transfer::{
    adaptive_chunk_size, inspect_offer_paths, prepare_offer_items, receive_transfer_with_offer,
    send_transfer_session, QueuedTransfer, TransferControlSignal, TransferError, TransferEvent,
    TransferPriority, TransferQueue, TransferRecoveryStore, TransferRole, TransferState,
};
use anything_transport::{
    ConnectionDiagnostics, ConnectionManager, RelayClient, SignalingClient, TransportStream,
};

use crate::{
    clipboard::{ClipboardDirection, ClipboardEntry, ClipboardSharing},
    config::AnythingConfig,
    diagnostics::{DiagnosticsSnapshot, DiagnosticsSystem},
    fs_adapter::FileSystemAdapter,
    history::{HistoryStatus, TransferHistory, TransferHistoryEntry},
    nat_upnp::{try_map_upnp_ports, UpnpResult},
    notifications::{AppNotification, NotificationKind, NotificationManager},
    platform::PlatformAdapter,
    web_portal::{BrowserShareSummary, WebPortalServer},
    CoreError,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirewallStatus {
    pub supported: bool,
    pub allowed: bool,
    pub exe_path: String,
    pub details: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdentitySummary {
    pub device_id: String,
    pub display_name: String,
    pub platform: Platform,
    pub fingerprint_hex: String,
    pub fingerprint_short: String,
    pub listen_port: u16,
    pub web_portal_port: Option<u16>,
    pub local_addrs: Vec<String>,
    #[serde(default)]
    pub wan_ip: Option<String>,
    #[serde(default)]
    pub upnp_mapped: bool,
    #[serde(default)]
    pub firewall_allowed: bool,
    #[serde(default)]
    pub personal_relay_url: Option<String>,
    #[serde(default)]
    pub personal_signaling_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteShareInfo {
    pub qr_uri: String,
    pub short_code: String,
    pub expires_at_unix_ms: i64,
    pub registered_with_signaling: bool,
    pub has_relay: bool,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomingTransferRequest {
    pub transfer_id: Uuid,
    pub sender_device_id: String,
    pub sender_name: String,
    pub sender_platform: Platform,
    pub sender_fingerprint_short: String,
    pub sas_code: String,
    pub items: Vec<TransferItemMeta>,
    pub total_bytes: u64,
    pub received_unix_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CoreEvent {
    DeviceUpdated { device: DeviceRecord },
    DeviceLost { device_id: String },
    IncomingTransfer { request: IncomingTransferRequest },
    TransferUpdated { transfer: QueuedTransfer },
    ClipboardReceived { entry: ClipboardEntry },
    Notification { notification: AppNotification },
    DiagnosticsUpdated { diagnostics: ConnectionDiagnostics },
}

#[derive(Clone)]
struct PendingPairingCreds {
    fingerprint_hex: String,
    token_id: String,
    secret_b64: String,
}

struct PendingApprovalHandle {
    request: IncomingTransferRequest,
    responder: oneshot::Sender<Option<PathBuf>>,
}

#[derive(Clone)]
struct OutboundJobMeta {
    target_device_id: String,
    paths: Vec<PathBuf>,
    priority: TransferPriority,
}

/// Unified async orchestrator connecting all 17 core Anything modules.
pub struct AnythingNode {
    config: Arc<RwLock<AnythingConfig>>,
    identity: DeviceIdentity,
    trust_store: TrustStore,
    pairing_manager: PairingTokenManager,
    device_manager: DeviceManager,
    connection_manager: ConnectionManager,
    transfer_queue: TransferQueue,
    recovery_store: TransferRecoveryStore,
    transfer_history: TransferHistory,
    clipboard: ClipboardSharing,
    notifications: NotificationManager,
    diagnostics: DiagnosticsSystem,
    events_tx: broadcast::Sender<CoreEvent>,
    bound_addr: Arc<RwLock<Option<SocketAddr>>>,
    pending_pairings: Arc<RwLock<HashMap<String, PendingPairingCreds>>>,
    pending_approvals: Arc<RwLock<HashMap<Uuid, PendingApprovalHandle>>>,
    outbound_jobs: Arc<RwLock<HashMap<Uuid, OutboundJobMeta>>>,
    discovery: Arc<RwLock<Option<Arc<DiscoveryEngine>>>>,
    relay_cancel: Arc<RwLock<Option<CancellationToken>>>,
    portal_cancel: Arc<RwLock<Option<CancellationToken>>>,
    personal_server_handles: Arc<RwLock<Vec<tokio::task::JoinHandle<()>>>>,
    upnp_state: Arc<RwLock<UpnpResult>>,
    web_portal: Arc<WebPortalServer>,
    cancel: CancellationToken,
}

impl AnythingNode {
    /// Initializes an [`AnythingNode`] from persistent storage inside `config.data_dir`.
    pub fn new(config: AnythingConfig) -> Result<Arc<Self>, CoreError> {
        let _ = FileSystemAdapter::ensure_writable_dir(&config.data_dir)?;
        let _ = FileSystemAdapter::ensure_writable_dir(&config.download_dir)?;

        let identity = DeviceIdentity::load_or_create(&config.data_dir.join("identity.key.json"))?;
        let trust_store = TrustStore::load_or_create(&config.data_dir.join("trust.json"))?;
        let pairing_manager = PairingTokenManager::new();
        let device_manager = DeviceManager::new(identity.device_id(), trust_store.clone());
        let connection_manager = ConnectionManager::new(
            identity.clone(),
            trust_store.clone(),
            device_manager.clone(),
        );
        let transfer_queue = TransferQueue::new(config.max_concurrent_transfers);
        let recovery_store = TransferRecoveryStore::new(config.data_dir.join("staging"))?;
        let transfer_history =
            TransferHistory::load_or_create(&config.data_dir.join("history.json"))?;
        let clipboard = ClipboardSharing::new();
        let notifications = NotificationManager::new();
        let (events_tx, _) = broadcast::channel(256);
        let cfg_lock = Arc::new(RwLock::new(config));
        let web_portal = Arc::new(WebPortalServer::new(
            Arc::clone(&cfg_lock),
            transfer_history.clone(),
            clipboard.clone(),
            notifications.clone(),
            events_tx.clone(),
            identity.device_id().to_string(),
        ));

        Ok(Arc::new(Self {
            config: cfg_lock,
            identity,
            trust_store,
            pairing_manager,
            device_manager,
            connection_manager,
            transfer_queue,
            recovery_store,
            transfer_history,
            clipboard,
            notifications,
            diagnostics: DiagnosticsSystem::new(),
            events_tx,
            bound_addr: Arc::new(RwLock::new(None)),
            pending_pairings: Arc::new(RwLock::new(HashMap::new())),
            pending_approvals: Arc::new(RwLock::new(HashMap::new())),
            outbound_jobs: Arc::new(RwLock::new(HashMap::new())),
            discovery: Arc::new(RwLock::new(None)),
            relay_cancel: Arc::new(RwLock::new(None)),
            portal_cancel: Arc::new(RwLock::new(None)),
            personal_server_handles: Arc::new(RwLock::new(Vec::new())),
            upnp_state: Arc::new(RwLock::new(UpnpResult::default())),
            web_portal,
            cancel: CancellationToken::new(),
        }))
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<CoreEvent> {
        self.events_tx.subscribe()
    }

    /// Binds the encrypted TCP listener (with ephemeral fallback if busy),
    /// starts local discovery (mDNS + UDP beacon), starts the Browser Share Portal,
    /// and connects the optional background Relay Inbox listener.
    pub async fn start(self: &Arc<Self>) -> Result<SocketAddr, CoreError> {
        let cfg = self.config.read().expect("config lock poisoned").clone();
        let bind_addr = format!("0.0.0.0:{}", cfg.listen_port);
        let listener = match TcpListener::bind(&bind_addr).await {
            Ok(l) => l,
            Err(err) if err.kind() == std::io::ErrorKind::AddrInUse && cfg.listen_port != 0 => {
                warn!("Port {} already in use, binding ephemeral fallback port", cfg.listen_port);
                let l = TcpListener::bind("0.0.0.0:0").await?;
                if let Ok(actual) = l.local_addr() {
                    self.push_notification(
                        NotificationKind::Warning,
                        "Port Reassigned",
                        format!(
                            "Port {} was busy; listening on port {} instead.",
                            cfg.listen_port,
                            actual.port()
                        ),
                    );
                }
                l
            }
            Err(err) => return Err(err.into()),
        };
        let actual_addr = listener.local_addr()?;
        *self.bound_addr.write().expect("bound addr lock") = Some(actual_addr);
        info!("Anything node {} listening on {}", self.identity.device_id(), actual_addr);

        self.restart_discovery_inner(&cfg, actual_addr.port()).await;
        self.restart_personal_servers(&cfg).await;
        self.restart_relay_listener(&cfg);
        self.restart_web_portal(&cfg).await;
        self.spawn_upnp_refresh(&cfg);

        // Accept incoming TCP connections.
        let node_accept = Arc::clone(self);
        let cancel_accept = self.cancel.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel_accept.cancelled() => break,
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((tcp, remote_addr)) => {
                                let _ = tcp.set_nodelay(true);
                                let node = Arc::clone(&node_accept);
                                tokio::spawn(async move {
                                    if let Err(err) = node
                                        .handle_incoming_stream(
                                            TransportStream::DirectTcp(tcp),
                                            Some(remote_addr.ip()),
                                        )
                                        .await
                                    {
                                        debug!("incoming peer session ended: {err}");
                                    }
                                });
                            }
                            Err(e) => {
                                warn!("TCP accept error: {e}");
                                tokio::time::sleep(Duration::from_millis(100)).await;
                            }
                        }
                    }
                }
            }
        });

        Ok(actual_addr)
    }

    async fn restart_discovery_inner(self: &Arc<Self>, cfg: &AnythingConfig, listen_port: u16) {
        if let Some(prev) = self.discovery.write().expect("discovery lock").take() {
            prev.shutdown();
        }
        let ann = DeviceAnnouncement {
            protocol_version: PROTOCOL_VERSION,
            device_id: self.identity.device_id().to_string(),
            display_name: cfg.device_name.clone(),
            platform: PlatformAdapter::current_platform(),
            listen_port,
            fingerprint_short: self.identity.fingerprint_short().to_string(),
            capabilities: PlatformAdapter::device_capabilities(),
        };
        let disc_cfg = DiscoveryConfig {
            enable_mdns: cfg.enable_mdns,
            enable_udp_beacon: cfg.enable_udp_beacon,
            udp_beacon_port: cfg.udp_discovery_port,
            session_scope: cfg.session_scope.clone(),
            ..Default::default()
        };
        let disc = Arc::new(DiscoveryEngine::new(
            self.device_manager.clone(),
            ann,
            disc_cfg,
        ));
        if cfg.enable_mdns || cfg.enable_udp_beacon {
            if let Err(err) = disc.start().await {
                warn!("discovery startup warning: {err}");
                self.diagnostics
                    .record_notice(format!("Discovery startup notice: {err}"));
            }
        }
        let mut disc_rx = disc.subscribe();
        *self.discovery.write().expect("discovery lock") = Some(disc);

        let node_disc = Arc::clone(self);
        let cancel_disc = self.cancel.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel_disc.cancelled() => break,
                    ev = disc_rx.recv() => {
                        match ev {
                            Ok(DiscoveryEvent::DeviceDiscovered(device)) => {
                                let _ = node_disc.events_tx.send(CoreEvent::DeviceUpdated { device });
                            }
                            Ok(DiscoveryEvent::DeviceLost(device_id)) => {
                                let _ = node_disc.events_tx.send(CoreEvent::DeviceLost { device_id });
                            }
                            Ok(DiscoveryEvent::Notice(msg)) => {
                                node_disc.diagnostics.record_notice(msg);
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => {}
                            Err(broadcast::error::RecvError::Closed) => break,
                        }
                    }
                }
            }
        });
    }

    async fn restart_personal_servers(self: &Arc<Self>, cfg: &AnythingConfig) {
        {
            let mut guard = self
                .personal_server_handles
                .write()
                .expect("personal servers lock");
            for h in guard.drain(..) {
                h.abort();
            }
        }
        if !cfg.host_personal_relay {
            return;
        }
        let mut new_handles = Vec::new();
        match anything_relay::start_relay_server(
            "0.0.0.0:48722",
            anything_relay::RelayConfig::default(),
        )
        .await
        {
            Ok((addr, h)) => {
                info!("Personal Anything Relay server running at ws://{addr}");
                new_handles.push(h);
            }
            Err(e) => {
                warn!("Personal relay server bind failed: {e}");
                self.push_notification(
                    NotificationKind::Warning,
                    "Personal Relay Unavailable",
                    format!("Could not bind port 48722: {e}"),
                );
            }
        }
        match anything_signaling::start_signaling_server(
            "0.0.0.0:48723",
            anything_signaling::RateLimitConfig::default(),
        )
        .await
        {
            Ok((addr, h)) => {
                info!("Personal Anything Signaling server running at ws://{addr}");
                new_handles.push(h);
            }
            Err(e) => {
                warn!("Personal signaling server bind failed: {e}");
                self.push_notification(
                    NotificationKind::Warning,
                    "Personal Signaling Unavailable",
                    format!("Could not bind port 48723: {e}"),
                );
            }
        }
        *self
            .personal_server_handles
            .write()
            .expect("personal servers lock") = new_handles;
    }

    fn effective_relay_url(&self, cfg: &AnythingConfig) -> Option<String> {
        if let Some(u) = cfg.relay_url.clone().filter(|s| !s.trim().is_empty()) {
            return Some(u);
        }
        if cfg.host_personal_relay {
            let upnp = self.upnp_state.read().expect("upnp lock").clone();
            if let Some(wan) = upnp.external_ip {
                return Some(format!("ws://{wan}:48722"));
            }
            if let Some(lan) = local_ipv4_addrs(48722).into_iter().next() {
                return Some(format!("ws://{lan}"));
            }
            return Some("ws://127.0.0.1:48722".into());
        }
        None
    }

    fn effective_signaling_url(&self, cfg: &AnythingConfig) -> Option<String> {
        if let Some(u) = cfg.signaling_url.clone().filter(|s| !s.trim().is_empty()) {
            return Some(u);
        }
        if cfg.host_personal_relay {
            let upnp = self.upnp_state.read().expect("upnp lock").clone();
            if let Some(wan) = upnp.external_ip {
                return Some(format!("ws://{wan}:48723"));
            }
            if let Some(lan) = local_ipv4_addrs(48723).into_iter().next() {
                return Some(format!("ws://{lan}"));
            }
            return Some("ws://127.0.0.1:48723".into());
        }
        None
    }

    fn spawn_upnp_refresh(self: &Arc<Self>, cfg: &AnythingConfig) {
        if !cfg.enable_upnp {
            *self.upnp_state.write().expect("upnp lock") = UpnpResult::default();
            return;
        }
        let node = Arc::clone(self);
        let listen_port = self.local_listen_port();
        let portal_port = if cfg.enable_web_portal {
            self.web_portal.bound_port().unwrap_or(cfg.web_portal_port)
        } else {
            0
        };
        let host_relay = cfg.host_personal_relay;
        tokio::spawn(async move {
            let mut targets: Vec<(u16, &str)> = vec![(listen_port, "Anything Share")];
            if portal_port != 0 {
                targets.push((portal_port, "Anything Web Portal"));
            }
            if host_relay {
                targets.push((48722, "Anything Relay"));
                targets.push((48723, "Anything Signaling"));
            }
            let res = try_map_upnp_ports(&targets).await;
            if let Some(ext) = &res.external_ip {
                info!(
                    "UPnP router mapped external IP {} ports {:?}",
                    ext, res.mapped_ports
                );
            }
            *node.upnp_state.write().expect("upnp lock") = res;
        });
    }

    fn restart_relay_listener(self: &Arc<Self>, cfg: &AnythingConfig) {
        if let Some(prev) = self.relay_cancel.write().expect("relay cancel lock").take() {
            prev.cancel();
        }
        let Some(relay_url) = self.effective_relay_url(cfg) else {
            return;
        };
        let token = self.cancel.child_token();
        *self.relay_cancel.write().expect("relay cancel lock") = Some(token.clone());
        let node = Arc::clone(self);
        let room_id = format!("device:{}", self.identity.device_id());
        tokio::spawn(async move {
            let client = RelayClient::new();
            loop {
                if token.is_cancelled() {
                    break;
                }
                match tokio::select! {
                    _ = token.cancelled() => return,
                    res = client.connect_room(&relay_url, &room_id, "responder") => res,
                } {
                    Ok(relay_stream) => {
                        let peer_node = Arc::clone(&node);
                        let handle = tokio::spawn(async move {
                            if let Err(err) = peer_node
                                .handle_incoming_stream(TransportStream::Relay(relay_stream), None)
                                .await
                            {
                                debug!("relay incoming session ended: {err}");
                            }
                        });
                        // Wait until that session exits before re-registering the responder inbox room.
                        tokio::select! {
                            _ = token.cancelled() => break,
                            _ = handle => {
                                tokio::time::sleep(Duration::from_millis(200)).await;
                            }
                        }
                    }
                    Err(err) => {
                        debug!("relay inbox listener retry after error: {err}");
                        node.diagnostics
                            .record_notice(format!("Relay listener reconnecting: {err}"));
                        tokio::select! {
                            _ = token.cancelled() => break,
                            _ = tokio::time::sleep(Duration::from_secs(3)) => {}
                        }
                    }
                }
            }
        });
    }

    async fn restart_web_portal(self: &Arc<Self>, cfg: &AnythingConfig) {
        if let Some(prev) = self.portal_cancel.write().expect("portal cancel lock").take() {
            prev.cancel();
        }
        if !cfg.enable_web_portal {
            return;
        }
        let token = self.cancel.child_token();
        *self.portal_cancel.write().expect("portal cancel lock") = Some(token.clone());
        match self.web_portal.start(token).await {
            Ok(port) => {
                info!("Anything Browser Share Portal listening on http://0.0.0.0:{port}");
            }
            Err(err) => {
                warn!("Web portal bind warning: {err}");
                self.diagnostics
                    .record_notice(format!("Browser portal unavailable: {err}"));
            }
        }
    }

    pub fn shutdown(&self) {
        self.cancel.cancel();
        if let Some(c) = self.relay_cancel.write().expect("relay cancel lock").take() {
            c.cancel();
        }
        if let Some(c) = self.portal_cancel.write().expect("portal cancel lock").take() {
            c.cancel();
        }
        if let Some(disc) = self.discovery.read().expect("discovery lock").as_ref() {
            disc.shutdown();
        }
        for h in self
            .personal_server_handles
            .write()
            .expect("personal servers lock")
            .drain(..)
        {
            h.abort();
        }
    }

    pub fn local_listen_port(&self) -> u16 {
        self.bound_addr
            .read()
            .expect("bound addr lock")
            .map(|a| a.port())
            .unwrap_or_else(|| self.config.read().expect("config lock").listen_port)
    }

    pub fn identity_summary(&self) -> IdentitySummary {
        let cfg = self.config.read().expect("config lock").clone();
        let port = self.local_listen_port();
        let mut addrs = local_ipv4_addrs(port);
        if addrs.is_empty() {
            addrs.push(format!("127.0.0.1:{port}"));
        }
        let upnp = self.upnp_state.read().expect("upnp lock").clone();
        let fw = check_windows_firewall();
        let (personal_relay_url, personal_signaling_url) = if cfg.host_personal_relay {
            (
                self.effective_relay_url(&cfg),
                self.effective_signaling_url(&cfg),
            )
        } else {
            (None, None)
        };
        IdentitySummary {
            device_id: self.identity.device_id().to_string(),
            display_name: cfg.device_name,
            platform: PlatformAdapter::current_platform(),
            fingerprint_hex: self.identity.fingerprint_hex().to_string(),
            fingerprint_short: self.identity.fingerprint_short().to_string(),
            listen_port: port,
            web_portal_port: self.web_portal.bound_port(),
            local_addrs: addrs,
            wan_ip: upnp.external_ip,
            upnp_mapped: !upnp.mapped_ports.is_empty(),
            firewall_allowed: fw.allowed,
            personal_relay_url,
            personal_signaling_url,
        }
    }

    /// Generates an ephemeral QR pairing URI & short code without exposing long-term private keys.
    pub fn create_pairing_qr(&self, ttl_secs: i64) -> Result<IssuedPairing, CoreError> {
        let cfg = self.config.read().expect("config lock").clone();
        let summary = self.identity_summary();
        let relay_url = self.effective_relay_url(&cfg);
        let mut addrs = summary.local_addrs;
        if summary.upnp_mapped {
            if let Some(wan) = summary.wan_ip {
                let wan_ep = format!("{wan}:{}", summary.listen_port);
                if !addrs.contains(&wan_ep) {
                    addrs.push(wan_ep);
                }
            }
        }
        let issued = self.pairing_manager.issue_pairing(
            &self.identity,
            &summary.display_name,
            summary.platform,
            addrs,
            relay_url,
            ttl_secs,
        )?;
        Ok(issued)
    }

    /// Creates an ephemeral pairing code & QR URI and, when a Signaling URL is configured,
    /// publishes the short code so remote peers anywhere on the internet can connect with just the code.
    pub async fn create_remote_share(&self, ttl_secs: i64) -> Result<RemoteShareInfo, CoreError> {
        let issued = self.create_pairing_qr(ttl_secs)?;
        let cfg = self.config.read().expect("config lock").clone();
        let has_relay = self.effective_relay_url(&cfg).is_some();
        let mut registered_with_signaling = false;
        if let Some(sig_url) = self.effective_signaling_url(&cfg) {
            let client = SignalingClient::new();
            if client
                .register_code(&sig_url, &issued.payload.short_code, &issued.qr_uri, ttl_secs)
                .await
                .is_ok()
            {
                registered_with_signaling = true;
            }
        }
        Ok(RemoteShareInfo {
            qr_uri: issued.qr_uri,
            short_code: issued.payload.short_code,
            expires_at_unix_ms: issued.payload.expires_at_unix_ms,
            registered_with_signaling,
            has_relay,
            device_id: issued.payload.device_id,
        })
    }

    /// Connects either via a full `anything://pair?...` URI or via a short code (`ANY-XXXX-YYYY`)
    /// resolved from the configured Signaling server for cross-network Anywhere sharing.
    pub async fn pair_with_remote_code(&self, code_or_uri: &str) -> Result<DeviceRecord, CoreError> {
        let trimmed = code_or_uri.trim();
        if trimmed.starts_with("anything://") {
            return self.pair_with_uri(trimmed);
        }
        let norm = anything_protocol::normalize_short_code(trimmed);
        let cfg = self.config.read().expect("config lock").clone();
        let sig_url = self.effective_signaling_url(&cfg).ok_or_else(|| {
            CoreError::InvalidConfig(
                "No Code Server (Signaling URL) configured. Paste the full anything://pair?... link or set a Signaling URL / enable Host Relay."
                    .into(),
            )
        })?;
        let uri = SignalingClient::new()
            .lookup_code(&sig_url, &norm)
            .await?
            .ok_or_else(|| {
                CoreError::InvalidConfig(format!(
                    "Pairing code {norm} was not found or has expired on the signaling server."
                ))
            })?;
        self.pair_with_uri(&uri)
    }

    /// Creates a Browser Share Portal link (`http://<lan-ip>:<portal_port>/?token=...`) so any
    /// browser on Chrome/Safari/iPhone/Android/macOS/Linux can download or send files securely.
    pub fn create_browser_share_link(
        &self,
        paths: Vec<PathBuf>,
        ttl_secs: i64,
    ) -> Result<BrowserShareSummary, CoreError> {
        let upnp = self.upnp_state.read().expect("upnp lock").clone();
        let wan_ip = if upnp.mapped_ports.contains(&self.web_portal.bound_port().unwrap_or(0)) {
            upnp.external_ip.as_deref().map(|s| s.to_string())
        } else {
            None
        };
        self.web_portal
            .create_share_with_external(&paths, ttl_secs, wan_ip.as_deref())
    }

    /// Parses a scanned/pasted `anything://pair?...` URI, registers the peer device, and
    /// stores the temporary pairing credentials for the authenticated handshake.
    pub fn pair_with_uri(&self, uri: &str) -> Result<DeviceRecord, CoreError> {
        let payload: PairingPayload = anything_protocol::parse_pairing_uri(uri)?;
        if Utc::now().timestamp_millis() > payload.expires_at_unix_ms {
            return Err(CoreError::Security(
                anything_security::SecurityError::InvalidOrExpiredPairing(
                    "QR pairing code has expired".into(),
                ),
            ));
        }
        let rec = self
            .device_manager
            .upsert_pairing_payload(&payload)
            .ok_or_else(|| CoreError::InvalidConfig("cannot pair with self".into()))?;
        self.pending_pairings.write().expect("pairings lock").insert(
            payload.device_id.clone(),
            PendingPairingCreds {
                fingerprint_hex: payload.fingerprint_hex,
                token_id: payload.token_id,
                secret_b64: payload.pairing_secret_b64,
            },
        );
        let _ = self.events_tx.send(CoreEvent::DeviceUpdated {
            device: rec.clone(),
        });
        Ok(rec)
    }

    /// Registers a manual `ip[:port]` or domain endpoint when local multicast discovery is unavailable.
    pub fn register_manual_peer(
        &self,
        device_id: impl Into<String>,
        display_name: impl Into<String>,
        platform: Platform,
        addr: String,
    ) -> DeviceRecord {
        let normalized_addr = normalize_endpoint_addr(&addr);
        let id = device_id.into();
        let name = display_name.into();
        let ann = DeviceAnnouncement {
            protocol_version: PROTOCOL_VERSION,
            device_id: id,
            display_name: name,
            platform,
            listen_port: normalized_addr
                .rsplit(':')
                .next()
                .and_then(|p| p.parse::<u16>().ok())
                .unwrap_or(anything_protocol::DEFAULT_LISTEN_PORT),
            fingerprint_short: "MANUAL-ENDPOINT".into(),
            capabilities: PlatformAdapter::device_capabilities(),
        };
        let rec = self
            .device_manager
            .upsert_discovery(
                &ann,
                vec![normalized_addr],
                anything_device::EndpointSource::Manual,
            )
            .expect("manual device id cannot match self");
        let _ = self.events_tx.send(CoreEvent::DeviceUpdated {
            device: rec.clone(),
        });
        rec
    }

    /// Starts listening on an optional relay room so peers behind strict NATs can connect.
    pub async fn accept_via_relay(
        self: &Arc<Self>,
        relay_ws_url: &str,
        room_id: &str,
    ) -> Result<(), CoreError> {
        let client = RelayClient::new();
        let relay_stream = client
            .connect_room(relay_ws_url, room_id, "responder")
            .await?;
        self.handle_incoming_stream(TransportStream::Relay(relay_stream), None)
            .await
    }

    async fn handle_incoming_stream(
        self: &Arc<Self>,
        stream: TransportStream,
        remote_ip: Option<std::net::IpAddr>,
    ) -> Result<(), CoreError> {
        let cfg = self.config.read().expect("config lock").clone();
        let hs_cfg = HandshakeConfig {
            display_name: cfg.device_name.clone(),
            platform: PlatformAdapter::current_platform(),
            listen_port: Some(self.local_listen_port()),
            require_pairing_or_trust: false,
            ..Default::default()
        };
        let mut session = server_handshake(
            stream,
            &self.identity,
            &self.pairing_manager,
            &self.trust_store,
            hs_cfg,
        )
        .await?;

        if session.metadata.paired_via_token {
            self.device_manager.sync_trusted_devices();
            self.push_notification(
                NotificationKind::DevicePaired,
                "Device Paired",
                format!("{} paired securely", session.metadata.peer_display_name),
            );
        }
        let _ = self
            .trust_store
            .mark_connected(&session.metadata.peer_device_id);
        if let Some(ip) = remote_ip {
            if !ip.is_loopback() && !ip.is_unspecified() {
                let peer_port = session
                    .metadata
                    .peer_listen_port
                    .unwrap_or(anything_protocol::DEFAULT_LISTEN_PORT);
                let ann = DeviceAnnouncement {
                    protocol_version: PROTOCOL_VERSION,
                    device_id: session.metadata.peer_device_id.clone(),
                    display_name: session.metadata.peer_display_name.clone(),
                    platform: session.metadata.peer_platform,
                    listen_port: peer_port,
                    fingerprint_short: session.metadata.peer_fingerprint_hex[..16.min(session.metadata.peer_fingerprint_hex.len())].to_ascii_uppercase(),
                    capabilities: PlatformAdapter::device_capabilities(),
                };
                let _ = self.device_manager.upsert_discovery(
                    &ann,
                    vec![format!("{ip}:{peer_port}")],
                    anything_device::EndpointSource::Manual,
                );
            }
        }
        self.device_manager.set_status(
            &session.metadata.peer_device_id,
            DeviceStatus::Connected,
            None,
        );
        if let Some(dev) = self.device_manager.get(&session.metadata.peer_device_id) {
            let _ = self.events_tx.send(CoreEvent::DeviceUpdated { device: dev });
        }

        let peer_id = session.metadata.peer_device_id.clone();
        let peer_name = session.metadata.peer_display_name.clone();
        let peer_platform = session.metadata.peer_platform;
        let peer_fp_short = if session.metadata.peer_fingerprint_hex.len() >= 16 {
            let u = session.metadata.peer_fingerprint_hex.to_ascii_uppercase();
            format!("{}-{}-{}-{}", &u[0..4], &u[4..8], &u[8..12], &u[12..16])
        } else {
            session.metadata.peer_fingerprint_hex.clone()
        };
        let sas_code = session.metadata.sas_code.clone();

        loop {
            let pkt = match session.recv_packet().await {
                Ok(p) => p,
                Err(_) => break,
            };

            match pkt {
                WirePacket::Control(ControlMessage::DiagnosticPing { seq, sent_at_ms }) => {
                    session
                        .send_control(&ControlMessage::DiagnosticPong {
                            seq,
                            sent_at_ms,
                            responder_rx_ms: Utc::now().timestamp_millis(),
                        })
                        .await?;
                }
                WirePacket::Control(ControlMessage::ClipboardPush {
                    clip_id,
                    content_type,
                    text,
                    source_device_name,
                    ..
                }) => {
                    let allow = self.can_accept_clipboard(&peer_id)
                        && ClipboardSharing::validate_text(&text).is_ok();
                    if allow {
                        let entry = self.clipboard.record(
                            clip_id,
                            ClipboardDirection::Received,
                            content_type,
                            text,
                            &peer_id,
                            &source_device_name,
                        );
                        self.push_notification(
                            NotificationKind::ClipboardReceived,
                            "Clipboard Received",
                            format!("Snippet from {}", source_device_name),
                        );
                        let _ = self.events_tx.send(CoreEvent::ClipboardReceived { entry });
                    }
                    session
                        .send_control(&ControlMessage::ClipboardAck {
                            clip_id,
                            accepted: allow,
                            reason: (!allow).then(|| {
                                "clipboard sharing disabled or peer lacks clipboard permission".into()
                            }),
                        })
                        .await?;
                }
                WirePacket::Control(offer @ ControlMessage::TransferOffer { .. }) => {
                    self.handle_incoming_transfer_offer(
                        session,
                        offer,
                        peer_id.clone(),
                        peer_name.clone(),
                        peer_platform,
                        peer_fp_short,
                        sas_code,
                    )
                    .await?;
                    break;
                }
                _ => {}
            }
        }

        self.device_manager.mark_disconnected(&peer_id);
        if let Some(dev) = self.device_manager.get(&peer_id) {
            let _ = self.events_tx.send(CoreEvent::DeviceUpdated { device: dev });
        }
        Ok(())
    }

    async fn handle_incoming_transfer_offer(
        self: &Arc<Self>,
        session: anything_security::EncryptedSession<TransportStream>,
        offer_msg: ControlMessage,
        peer_id: String,
        peer_name: String,
        peer_platform: Platform,
        peer_fp_short: String,
        sas_code: String,
    ) -> Result<(), CoreError> {
        let (transfer_id, items, total_bytes, requires_acceptance) = match &offer_msg {
            ControlMessage::TransferOffer {
                transfer_id,
                items,
                total_bytes,
                requires_acceptance,
                ..
            } => (*transfer_id, items.clone(), *total_bytes, *requires_acceptance),
            _ => unreachable!(),
        };

        let item_names: Vec<String> = items.iter().map(|i| i.relative_path.clone()).collect();
        let control_rx = self.transfer_queue.enqueue(
            transfer_id,
            TransferRole::Receiver,
            peer_id.clone(),
            peer_name.clone(),
            TransferPriority::Normal,
            item_names.clone(),
            total_bytes,
        );
        self.transfer_queue
            .update_state(transfer_id, TransferState::AwaitingAcceptance, None);
        if let Some(t) = self.transfer_queue.get(transfer_id) {
            let _ = self.events_tx.send(CoreEvent::TransferUpdated { transfer: t });
        }

        let cfg = self.config.read().expect("config lock").clone();
        let _ = requires_acceptance;
        let auto_accept = cfg.auto_accept_trusted
            && self
                .trust_store
                .get(&peer_id)
                .map(|t| t.auto_accept_transfers)
                .unwrap_or(false);

        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<TransferEvent>();
        let node_ev = Arc::clone(self);
        let ev_forward = tokio::spawn(async move {
            while let Some(ev) = ev_rx.recv().await {
                if let TransferEvent::Progress(prog) = ev {
                    node_ev.transfer_queue.update_progress(&prog);
                    if let Some(t) = node_ev.transfer_queue.get(prog.transfer_id) {
                        let _ = node_ev.events_tx.send(CoreEvent::TransferUpdated { transfer: t });
                    }
                }
            }
        });

        let node_approve = Arc::clone(self);
        let download_dir = cfg.download_dir.clone();
        let default_dir = download_dir.clone();
        let items_for_req = items.clone();
        let peer_name_for_req = peer_name.clone();
        let result = receive_transfer_with_offer(
            session,
            offer_msg,
            &default_dir,
            &self.recovery_store,
            control_rx,
            Some(ev_tx),
            move |_| async move {
                if auto_accept {
                    return Some(download_dir);
                }
                let (tx, rx) = oneshot::channel();
                let req = IncomingTransferRequest {
                    transfer_id,
                    sender_device_id: peer_id,
                    sender_name: peer_name_for_req.clone(),
                    sender_platform: peer_platform,
                    sender_fingerprint_short: peer_fp_short,
                    sas_code,
                    items: items_for_req,
                    total_bytes,
                    received_unix_ms: Utc::now().timestamp_millis(),
                };
                node_approve
                    .pending_approvals
                    .write()
                    .expect("approvals lock")
                    .insert(
                        transfer_id,
                        PendingApprovalHandle {
                            request: req.clone(),
                            responder: tx,
                        },
                    );
                node_approve.push_notification(
                    NotificationKind::IncomingTransfer,
                    "Incoming Transfer Request",
                    format!(
                        "{} wants to send {} item(s)",
                        peer_name_for_req,
                        req.items.len()
                    ),
                );
                let _ = node_approve
                    .events_tx
                    .send(CoreEvent::IncomingTransfer { request: req });

                match tokio::time::timeout(Duration::from_secs(600), rx).await {
                    Ok(Ok(choice)) => choice,
                    _ => {
                        node_approve
                            .pending_approvals
                            .write()
                            .expect("approvals lock")
                            .remove(&transfer_id);
                        None
                    }
                }
            },
        )
        .await;

        ev_forward.abort();

        match result {
            Ok(outcome) => {
                self.transfer_queue
                    .update_state(transfer_id, TransferState::Completed, None);
                let _ = self.transfer_history.record(TransferHistoryEntry {
                    transfer_id,
                    role: TransferRole::Receiver,
                    peer_device_id: outcome.transfer_id.to_string(),
                    peer_name: peer_name.clone(),
                    items: item_names,
                    total_bytes: outcome.total_bytes,
                    transferred_bytes: outcome.transferred_bytes,
                    resumed_bytes: outcome.resumed_bytes,
                    average_speed_bytes_per_sec: outcome.average_speed_bytes_per_sec,
                    status: HistoryStatus::Completed,
                    saved_paths: outcome.saved_files,
                    error: None,
                    timestamp_unix_ms: Utc::now().timestamp_millis(),
                });
                self.push_notification(
                    NotificationKind::TransferCompleted,
                    "Transfer Received",
                    format!("Completed transfer from {}", peer_name),
                );
            }
            Err(TransferError::Paused) => {
                self.transfer_queue
                    .update_state(transfer_id, TransferState::Paused, None);
            }
            Err(TransferError::Rejected(reason)) => {
                self.transfer_queue.update_state(
                    transfer_id,
                    TransferState::Rejected,
                    Some(reason.clone()),
                );
                let _ = self.transfer_history.record(TransferHistoryEntry {
                    transfer_id,
                    role: TransferRole::Receiver,
                    peer_device_id: "".into(),
                    peer_name,
                    items: item_names,
                    total_bytes,
                    transferred_bytes: 0,
                    resumed_bytes: 0,
                    average_speed_bytes_per_sec: 0.0,
                    status: HistoryStatus::Rejected,
                    saved_paths: Vec::new(),
                    error: Some(reason),
                    timestamp_unix_ms: Utc::now().timestamp_millis(),
                });
            }
            Err(TransferError::Canceled(reason)) => {
                self.transfer_queue.update_state(
                    transfer_id,
                    TransferState::Canceled,
                    Some(reason.clone()),
                );
                let _ = self.transfer_history.record(TransferHistoryEntry {
                    transfer_id,
                    role: TransferRole::Receiver,
                    peer_device_id: "".into(),
                    peer_name,
                    items: item_names,
                    total_bytes,
                    transferred_bytes: 0,
                    resumed_bytes: 0,
                    average_speed_bytes_per_sec: 0.0,
                    status: HistoryStatus::Canceled,
                    saved_paths: Vec::new(),
                    error: Some(reason),
                    timestamp_unix_ms: Utc::now().timestamp_millis(),
                });
            }
            Err(err) => {
                let msg = err.to_string();
                self.transfer_queue
                    .update_state(transfer_id, TransferState::Failed, Some(msg.clone()));
                self.push_notification(
                    NotificationKind::TransferFailed,
                    "Transfer Failed",
                    msg,
                );
            }
        }

        if let Some(t) = self.transfer_queue.get(transfer_id) {
            let _ = self.events_tx.send(CoreEvent::TransferUpdated { transfer: t });
        }
        Ok(())
    }

    pub fn accept_incoming_transfer(
        &self,
        transfer_id: Uuid,
        save_dir_override: Option<PathBuf>,
    ) -> Result<(), CoreError> {
        let handle = self
            .pending_approvals
            .write()
            .expect("approvals lock")
            .remove(&transfer_id)
            .ok_or_else(|| CoreError::TransferNotFound(transfer_id.to_string()))?;
        let dir = save_dir_override
            .unwrap_or_else(|| self.config.read().expect("config lock").download_dir.clone());
        let _ = handle.responder.send(Some(dir));
        Ok(())
    }

    pub fn reject_incoming_transfer(&self, transfer_id: Uuid) -> Result<(), CoreError> {
        let handle = self
            .pending_approvals
            .write()
            .expect("approvals lock")
            .remove(&transfer_id)
            .ok_or_else(|| CoreError::TransferNotFound(transfer_id.to_string()))?;
        let _ = handle.responder.send(None);
        Ok(())
    }

    /// Queues and executes file/folder transfers to one or more devices (supporting broadcast sharing).
    pub async fn send_files(
        self: &Arc<Self>,
        target_device_ids: Vec<String>,
        paths: Vec<PathBuf>,
        priority: TransferPriority,
    ) -> Result<Vec<Uuid>, CoreError> {
        if target_device_ids.is_empty() || paths.is_empty() {
            return Err(CoreError::InvalidConfig(
                "at least one target device and one file/folder path are required".into(),
            ));
        }
        let mut ids = Vec::with_capacity(target_device_ids.len());
        for dev_id in target_device_ids {
            let transfer_id = Uuid::new_v4();
            self.enqueue_and_spawn_send(transfer_id, dev_id, paths.clone(), priority)
                .await?;
            ids.push(transfer_id);
        }
        Ok(ids)
    }

    async fn enqueue_and_spawn_send(
        self: &Arc<Self>,
        transfer_id: Uuid,
        target_device_id: String,
        paths: Vec<PathBuf>,
        priority: TransferPriority,
    ) -> Result<(), CoreError> {
        let device = self
            .device_manager
            .get(&target_device_id)
            .ok_or_else(|| CoreError::DeviceNotFound(target_device_id.clone()))?;
        let (item_names, total_bytes) = inspect_offer_paths(&paths)?;
        if item_names.is_empty() {
            return Err(CoreError::InvalidConfig(
                "selected paths contain no transferable files".into(),
            ));
        }

        let rx = if let Some(rx) = self.transfer_queue.resume_signal(transfer_id) {
            rx
        } else {
            self.transfer_queue.enqueue(
                transfer_id,
                TransferRole::Sender,
                device.device_id.clone(),
                device.display_name.clone(),
                priority,
                item_names.clone(),
                total_bytes,
            )
        };
        self.outbound_jobs.write().expect("jobs lock").insert(
            transfer_id,
            OutboundJobMeta {
                target_device_id: device.device_id.clone(),
                paths: paths.clone(),
                priority,
            },
        );
        if let Some(t) = self.transfer_queue.get(transfer_id) {
            let _ = self.events_tx.send(CoreEvent::TransferUpdated { transfer: t });
        }

        let node = Arc::clone(self);
        tokio::spawn(async move {
            let sem = node.transfer_queue.concurrency_semaphore();
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            node.execute_outbound_transfer(transfer_id, device, paths, rx)
                .await;
        });

        Ok(())
    }

    async fn execute_outbound_transfer(
        self: &Arc<Self>,
        transfer_id: Uuid,
        device: DeviceRecord,
        paths: Vec<PathBuf>,
        control_rx: watch::Receiver<TransferControlSignal>,
    ) {
        let cfg = self.config.read().expect("config lock").clone();
        let hs_cfg = self.build_client_handshake_config(&device.device_id, &cfg);
        let cancel = CancellationToken::new();

        let link = match self
            .connection_manager
            .connect_device(&device, hs_cfg, None, &cancel)
            .await
        {
            Ok(link) => link,
            Err(err) => {
                let msg = err.to_string();
                self.transfer_queue.update_state(
                    transfer_id,
                    TransferState::Failed,
                    Some(msg.clone()),
                );
                self.push_notification(NotificationKind::TransferFailed, "Transfer Failed", msg);
                if let Some(t) = self.transfer_queue.get(transfer_id) {
                    let _ = self.events_tx.send(CoreEvent::TransferUpdated { transfer: t });
                }
                return;
            }
        };

        let target_device_id = self.finalize_client_session_device(&device, &link.session.metadata);
        self.diagnostics.record_connection(link.diagnostics.clone());
        let _ = self
            .events_tx
            .send(CoreEvent::DiagnosticsUpdated {
                diagnostics: link.diagnostics.clone(),
            });

        let chunk_sz = adaptive_chunk_size(
            self.transfer_queue
                .get(transfer_id)
                .map(|t| t.total_bytes)
                .unwrap_or(0),
            Some(link.diagnostics.rtt_ms),
        )
        .max(cfg.chunk_size.min(anything_protocol::MAX_CHUNK_SIZE));

        let offer = match prepare_offer_items(transfer_id, &paths, chunk_sz).await {
            Ok(o) => o,
            Err(err) => {
                let msg = err.to_string();
                self.transfer_queue.update_state(
                    transfer_id,
                    TransferState::Failed,
                    Some(msg.clone()),
                );
                self.push_notification(NotificationKind::TransferFailed, "Transfer Failed", msg);
                if let Some(t) = self.transfer_queue.get(transfer_id) {
                    let _ = self.events_tx.send(CoreEvent::TransferUpdated { transfer: t });
                }
                return;
            }
        };
        let item_names: Vec<String> = offer
            .items
            .iter()
            .map(|i| i.meta.relative_path.clone())
            .collect();

        self.transfer_queue
            .update_state(transfer_id, TransferState::AwaitingAcceptance, None);
        if let Some(t) = self.transfer_queue.get(transfer_id) {
            let _ = self.events_tx.send(CoreEvent::TransferUpdated { transfer: t });
        }

        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<TransferEvent>();
        let node_ev = Arc::clone(self);
        let ev_forward = tokio::spawn(async move {
            while let Some(ev) = ev_rx.recv().await {
                if let TransferEvent::Progress(prog) = ev {
                    node_ev.transfer_queue.update_progress(&prog);
                    if let Some(t) = node_ev.transfer_queue.get(prog.transfer_id) {
                        let _ = node_ev.events_tx.send(CoreEvent::TransferUpdated { transfer: t });
                    }
                }
            }
        });

        let requires_acceptance = true;
        let peer_name = link.session.metadata.peer_display_name.clone();
        let res = send_transfer_session(
            link.session,
            self.identity.device_id(),
            &cfg.device_name,
            &offer,
            requires_acceptance,
            cfg.conflict_policy,
            control_rx,
            Some(ev_tx),
        )
        .await;

        ev_forward.abort();
        self.device_manager.mark_disconnected(&target_device_id);
        if let Some(dev) = self.device_manager.get(&target_device_id) {
            let _ = self.events_tx.send(CoreEvent::DeviceUpdated { device: dev });
        }

        match res {
            Ok(outcome) => {
                self.transfer_queue
                    .update_state(transfer_id, TransferState::Completed, None);
                let _ = self.transfer_history.record(TransferHistoryEntry {
                    transfer_id,
                    role: TransferRole::Sender,
                    peer_device_id: target_device_id,
                    peer_name: peer_name.clone(),
                    items: item_names,
                    total_bytes: outcome.total_bytes,
                    transferred_bytes: outcome.transferred_bytes,
                    resumed_bytes: outcome.resumed_bytes,
                    average_speed_bytes_per_sec: outcome.average_speed_bytes_per_sec,
                    status: HistoryStatus::Completed,
                    saved_paths: Vec::new(),
                    error: None,
                    timestamp_unix_ms: Utc::now().timestamp_millis(),
                });
                self.push_notification(
                    NotificationKind::TransferCompleted,
                    "Transfer Sent",
                    format!("Sent files to {}", peer_name),
                );
            }
            Err(TransferError::Paused) => {
                self.transfer_queue
                    .update_state(transfer_id, TransferState::Paused, None);
            }
            Err(TransferError::Canceled(reason)) => {
                self.transfer_queue.update_state(
                    transfer_id,
                    TransferState::Canceled,
                    Some(reason.clone()),
                );
                let _ = self.transfer_history.record(TransferHistoryEntry {
                    transfer_id,
                    role: TransferRole::Sender,
                    peer_device_id: device.device_id,
                    peer_name: device.display_name,
                    items: item_names,
                    total_bytes: offer.total_bytes,
                    transferred_bytes: 0,
                    resumed_bytes: 0,
                    average_speed_bytes_per_sec: 0.0,
                    status: HistoryStatus::Canceled,
                    saved_paths: Vec::new(),
                    error: Some(reason),
                    timestamp_unix_ms: Utc::now().timestamp_millis(),
                });
            }
            Err(TransferError::Rejected(reason)) => {
                self.transfer_queue.update_state(
                    transfer_id,
                    TransferState::Rejected,
                    Some(reason.clone()),
                );
                let _ = self.transfer_history.record(TransferHistoryEntry {
                    transfer_id,
                    role: TransferRole::Sender,
                    peer_device_id: device.device_id,
                    peer_name: device.display_name,
                    items: item_names,
                    total_bytes: offer.total_bytes,
                    transferred_bytes: 0,
                    resumed_bytes: 0,
                    average_speed_bytes_per_sec: 0.0,
                    status: HistoryStatus::Rejected,
                    saved_paths: Vec::new(),
                    error: Some(reason),
                    timestamp_unix_ms: Utc::now().timestamp_millis(),
                });
            }
            Err(err) => {
                let msg = err.to_string();
                self.transfer_queue
                    .update_state(transfer_id, TransferState::Failed, Some(msg.clone()));
                self.push_notification(NotificationKind::TransferFailed, "Transfer Failed", msg);
            }
        }

        if let Some(t) = self.transfer_queue.get(transfer_id) {
            let _ = self.events_tx.send(CoreEvent::TransferUpdated { transfer: t });
        }
    }

    pub fn pause_transfer(&self, transfer_id: Uuid) -> bool {
        let ok = self.transfer_queue.pause(transfer_id);
        if let Some(t) = self.transfer_queue.get(transfer_id) {
            let _ = self.events_tx.send(CoreEvent::TransferUpdated { transfer: t });
        }
        ok
    }

    pub async fn resume_or_retry_transfer(self: &Arc<Self>, transfer_id: Uuid) -> Result<(), CoreError> {
        let meta = self
            .outbound_jobs
            .read()
            .expect("jobs lock")
            .get(&transfer_id)
            .cloned()
            .ok_or_else(|| CoreError::TransferNotFound(transfer_id.to_string()))?;
        self.enqueue_and_spawn_send(
            transfer_id,
            meta.target_device_id,
            meta.paths,
            meta.priority,
        )
        .await
    }

    pub fn cancel_transfer(&self, transfer_id: Uuid, reason: &str) -> bool {
        let ok = self.transfer_queue.cancel(transfer_id, reason);
        if let Some(t) = self.transfer_queue.get(transfer_id) {
            let _ = self.events_tx.send(CoreEvent::TransferUpdated { transfer: t });
        }
        ok
    }

    /// Sends a text/link snippet to a peer device over an encrypted Anything session.
    pub async fn send_clipboard(
        self: &Arc<Self>,
        target_device_id: &str,
        text: String,
    ) -> Result<ClipboardEntry, CoreError> {
        ClipboardSharing::validate_text(&text).map_err(CoreError::InvalidConfig)?;
        let device = self
            .device_manager
            .get(target_device_id)
            .ok_or_else(|| CoreError::DeviceNotFound(target_device_id.to_string()))?;
        let cfg = self.config.read().expect("config lock").clone();
        let hs_cfg = self.build_client_handshake_config(&device.device_id, &cfg);
        let cancel = CancellationToken::new();
        let mut link = self
            .connection_manager
            .connect_device(&device, hs_cfg, None, &cancel)
            .await?;
        let target_id = self.finalize_client_session_device(&device, &link.session.metadata);

        let clip_id = Uuid::new_v4();
        let content_type = if text.starts_with("http://") || text.starts_with("https://") {
            "text/uri-list"
        } else {
            "text/plain"
        };
        let peer_name = link.session.metadata.peer_display_name.clone();
        link.session
            .send_control(&ControlMessage::ClipboardPush {
                clip_id,
                content_type: content_type.to_string(),
                text: text.clone(),
                source_device_name: cfg.device_name.clone(),
                timestamp_ms: Utc::now().timestamp_millis(),
            })
            .await?;

        match link.session.recv_packet().await? {
            WirePacket::Control(ControlMessage::ClipboardAck {
                accepted: true, ..
            }) => {
                let entry = self.clipboard.record(
                    clip_id,
                    ClipboardDirection::Sent,
                    content_type,
                    text,
                    &target_id,
                    &peer_name,
                );
                self.device_manager.mark_disconnected(&target_id);
                Ok(entry)
            }
            WirePacket::Control(ControlMessage::ClipboardAck {
                accepted: false,
                reason,
                ..
            }) => {
                self.device_manager.mark_disconnected(&target_id);
                Err(CoreError::PermissionDenied(
                    reason.unwrap_or_else(|| "clipboard rejected by peer".into()),
                ))
            }
            _ => {
                self.device_manager.mark_disconnected(&target_id);
                Err(CoreError::Transfer(TransferError::ProtocolState(
                    "unexpected response to clipboard push".into(),
                )))
            }
        }
    }

    /// Performs an encrypted diagnostic ping against a peer and measures round-trip time.
    pub async fn ping_device(
        self: &Arc<Self>,
        target_device_id: &str,
    ) -> Result<ConnectionDiagnostics, CoreError> {
        let device = self
            .device_manager
            .get(target_device_id)
            .ok_or_else(|| CoreError::DeviceNotFound(target_device_id.to_string()))?;
        let cfg = self.config.read().expect("config lock").clone();
        let hs_cfg = self.build_client_handshake_config(&device.device_id, &cfg);
        let cancel = CancellationToken::new();
        let mut link = self
            .connection_manager
            .connect_device(&device, hs_cfg, None, &cancel)
            .await?;
        let real_id = self.finalize_client_session_device(&device, &link.session.metadata);
        let t0 = Instant::now();
        link.session
            .send_control(&ControlMessage::DiagnosticPing {
                seq: 1,
                sent_at_ms: Utc::now().timestamp_millis(),
            })
            .await?;
        let _ = link.session.recv_packet().await?;
        let ping_ms = t0.elapsed().as_millis() as u32;
        let mut diag = link.diagnostics;
        diag.rtt_ms = ping_ms;
        self.diagnostics.record_connection(diag.clone());
        self.device_manager.mark_disconnected(&real_id);
        if let Some(dev) = self.device_manager.get(&real_id) {
            let _ = self.events_tx.send(CoreEvent::DeviceUpdated { device: dev });
        }
        Ok(diag)
    }

    /// Connects to a discovered/manual peer over an authenticated handshake and promotes it
    /// to explicitly trusted status in `trust.json` using its verified Ed25519 public key.
    pub async fn trust_discovered_device(
        self: &Arc<Self>,
        target_device_id: &str,
    ) -> Result<DeviceRecord, CoreError> {
        let device = self
            .device_manager
            .get(target_device_id)
            .ok_or_else(|| CoreError::DeviceNotFound(target_device_id.to_string()))?;
        let cfg = self.config.read().expect("config lock").clone();
        let hs_cfg = self.build_client_handshake_config(&device.device_id, &cfg);
        let cancel = CancellationToken::new();
        let link = self
            .connection_manager
            .connect_device(&device, hs_cfg, None, &cancel)
            .await?;
        let meta = link.session.metadata.clone();
        self.trust_store.trust_device(
            &meta.peer_public_key,
            &meta.peer_display_name,
            meta.peer_platform,
        )?;
        let real_id = self.finalize_client_session_device(&device, &meta);
        self.device_manager.mark_disconnected(&real_id);
        let updated = self
            .device_manager
            .get(&real_id)
            .ok_or_else(|| CoreError::DeviceNotFound(real_id.clone()))?;
        self.push_notification(
            NotificationKind::DevicePaired,
            "Device Trusted",
            format!("{} trusted (SAS {})", updated.display_name, meta.sas_code),
        );
        let _ = self.events_tx.send(CoreEvent::DeviceUpdated {
            device: updated.clone(),
        });
        Ok(updated)
    }

    fn finalize_client_session_device(
        &self,
        requested: &DeviceRecord,
        meta: &anything_security::SessionMetadata,
    ) -> String {
        if meta.paired_via_token {
            self.pending_pairings
                .write()
                .expect("pairings lock")
                .remove(&requested.device_id);
            self.pending_pairings
                .write()
                .expect("pairings lock")
                .remove(&meta.peer_device_id);
        }
        if requested.device_id != meta.peer_device_id {
            self.device_manager.migrate_manual_peer(
                &requested.device_id,
                &meta.peer_device_id,
                &meta.peer_display_name,
                meta.peer_platform,
                &meta.peer_fingerprint_hex,
            );
            let _ = self.events_tx.send(CoreEvent::DeviceLost {
                device_id: requested.device_id.clone(),
            });
        }
        self.device_manager.sync_trusted_devices();
        let _ = self.trust_store.mark_connected(&meta.peer_device_id);
        meta.peer_device_id.clone()
    }

    fn build_client_handshake_config(
        &self,
        peer_device_id: &str,
        cfg: &AnythingConfig,
    ) -> HandshakeConfig {
        let pairing = self
            .pending_pairings
            .read()
            .expect("pairings lock")
            .get(peer_device_id)
            .cloned();
        HandshakeConfig {
            display_name: cfg.device_name.clone(),
            platform: PlatformAdapter::current_platform(),
            expected_peer_fingerprint_hex: pairing.as_ref().map(|p| p.fingerprint_hex.clone()),
            pairing_credentials: pairing.map(|p| (p.token_id, p.secret_b64)),
            listen_port: Some(self.local_listen_port()),
            ..Default::default()
        }
    }

    fn can_accept_clipboard(&self, peer_device_id: &str) -> bool {
        let cfg = self.config.read().expect("config lock");
        if cfg.allow_clipboard_from_trusted {
            return self.trust_store.get(peer_device_id).is_some();
        }
        self.trust_store
            .get(peer_device_id)
            .map(|t| t.allow_clipboard)
            .unwrap_or(false)
    }

    fn push_notification(&self, kind: NotificationKind, title: &str, body: String) {
        let n = self.notifications.push(kind, title, body);
        let _ = self
            .events_tx
            .send(CoreEvent::Notification { notification: n });
    }

    pub fn list_devices(&self) -> Vec<DeviceRecord> {
        self.device_manager.list()
    }

    pub async fn refresh_discovery(&self) -> Result<Vec<DeviceRecord>, CoreError> {
        let disc = self.discovery.read().expect("discovery lock").clone();
        if let Some(d) = disc {
            let _ = d.refresh_now().await;
        }
        self.device_manager.sync_trusted_devices();
        Ok(self.device_manager.list())
    }

    pub fn list_trusted_devices(&self) -> Vec<TrustedDevice> {
        self.trust_store.list()
    }

    pub fn update_device_trust_permissions(
        &self,
        device_id: &str,
        auto_accept_transfers: Option<bool>,
        allow_clipboard: Option<bool>,
        allow_remote_browse: Option<bool>,
    ) -> Result<Option<TrustedDevice>, CoreError> {
        let updated = self.trust_store.update_permissions(
            device_id,
            auto_accept_transfers,
            allow_clipboard,
            allow_remote_browse,
        )?;
        self.device_manager.sync_trusted_devices();
        if let Some(dev) = self.device_manager.get(device_id) {
            let _ = self.events_tx.send(CoreEvent::DeviceUpdated { device: dev });
        }
        Ok(updated)
    }

    pub fn revoke_trusted_device(&self, device_id: &str) -> Result<bool, CoreError> {
        let revoked = self.trust_store.revoke_device(device_id)?;
        self.device_manager.sync_trusted_devices();
        if let Some(dev) = self.device_manager.get(device_id) {
            let _ = self.events_tx.send(CoreEvent::DeviceUpdated { device: dev });
        }
        Ok(revoked)
    }

    pub fn forget_device(&self, device_id: &str) -> bool {
        let removed = self.device_manager.remove_device(device_id);
        if removed {
            let _ = self.events_tx.send(CoreEvent::DeviceLost {
                device_id: device_id.to_string(),
            });
        }
        removed
    }

    pub fn list_transfers(&self) -> Vec<QueuedTransfer> {
        self.transfer_queue.list()
    }

    pub fn list_incoming_requests(&self) -> Vec<IncomingTransferRequest> {
        self.pending_approvals
            .read()
            .expect("approvals lock")
            .values()
            .map(|h| h.request.clone())
            .collect()
    }

    pub fn list_history(&self) -> Vec<TransferHistoryEntry> {
        self.transfer_history.list()
    }

    pub fn clear_history(&self) -> Result<(), CoreError> {
        self.transfer_history.clear()
    }

    pub fn list_clipboard(&self) -> Vec<ClipboardEntry> {
        self.clipboard.list()
    }

    pub fn list_notifications(&self) -> Vec<AppNotification> {
        self.notifications.list()
    }

    pub fn get_config(&self) -> AnythingConfig {
        self.config.read().expect("config lock").clone()
    }

    pub async fn update_config(
        self: &Arc<Self>,
        updated: AnythingConfig,
    ) -> Result<AnythingConfig, CoreError> {
        FileSystemAdapter::ensure_writable_dir(&updated.download_dir)?;
        let prev = self.config.read().expect("config lock").clone();
        updated.save()?;
        *self.config.write().expect("config lock") = updated.clone();

        let discovery_changed = prev.device_name != updated.device_name
            || prev.enable_mdns != updated.enable_mdns
            || prev.enable_udp_beacon != updated.enable_udp_beacon
            || prev.udp_discovery_port != updated.udp_discovery_port
            || prev.session_scope != updated.session_scope;
        if discovery_changed && self.bound_addr.read().expect("bound addr lock").is_some() {
            self.restart_discovery_inner(&updated, self.local_listen_port())
                .await;
        }
        if prev.host_personal_relay != updated.host_personal_relay
            && self.bound_addr.read().expect("bound addr lock").is_some()
        {
            self.restart_personal_servers(&updated).await;
            self.spawn_upnp_refresh(&updated);
        } else if (prev.enable_upnp != updated.enable_upnp
            || prev.enable_web_portal != updated.enable_web_portal
            || prev.web_portal_port != updated.web_portal_port)
            && self.bound_addr.read().expect("bound addr lock").is_some()
        {
            self.spawn_upnp_refresh(&updated);
        }
        if (prev.relay_url != updated.relay_url || prev.host_personal_relay != updated.host_personal_relay)
            && self.bound_addr.read().expect("bound addr lock").is_some()
        {
            self.restart_relay_listener(&updated);
        }
        if (prev.enable_web_portal != updated.enable_web_portal
            || prev.web_portal_port != updated.web_portal_port)
            && self.bound_addr.read().expect("bound addr lock").is_some()
        {
            self.restart_web_portal(&updated).await;
        }
        if prev.start_on_boot != updated.start_on_boot {
            apply_start_on_boot(updated.start_on_boot);
        }

        Ok(updated)
    }

    pub async fn test_remote_servers(
        &self,
        relay_url: Option<String>,
        signaling_url: Option<String>,
    ) -> Result<String, CoreError> {
        let mut results = Vec::new();
        if let Some(sig) = signaling_url.filter(|s| !s.trim().is_empty()) {
            let client = SignalingClient::new();
            match client.lookup_code(&sig, "ANY-PING-TEST").await {
                Ok(_) => results.push("Signaling server reachable".to_string()),
                Err(e) => return Err(CoreError::Transport(e)),
            }
        }
        if let Some(rel) = relay_url.filter(|s| !s.trim().is_empty()) {
            let client = RelayClient::new();
            let probe_room = format!("probe:{}", Uuid::new_v4().simple());
            match tokio::time::timeout(
                Duration::from_secs(6),
                client.connect_room(&rel, &probe_room, "initiator"),
            )
            .await
            {
                Ok(Ok(_)) => results.push("Relay server reachable".to_string()),
                Ok(Err(e)) => return Err(CoreError::Transport(e)),
                Err(_) => {
                    return Err(CoreError::InvalidConfig(
                        "Relay connection timed out (check URL, firewall, or port 48722)".into(),
                    ))
                }
            }
        }
        if results.is_empty() {
            Ok("Enter a Relay or Signaling URL first (or enable Host Long-Distance Server).".into())
        } else {
            Ok(results.join(" · "))
        }
    }

    pub fn diagnostics(&self) -> DiagnosticsSnapshot {
        let listen = self
            .bound_addr
            .read()
            .expect("bound addr lock")
            .map(|a| a.to_string())
            .unwrap_or_else(|| "not listening".into());
        let pending_ckpt = self.recovery_store.list_pending_checkpoints().len();
        let active_tx = self
            .transfer_queue
            .list()
            .into_iter()
            .filter(|t| matches!(t.state, TransferState::Active | TransferState::Queued))
            .count();
        self.diagnostics.snapshot(
            self.identity.device_id(),
            self.identity.fingerprint_short(),
            &listen,
            pending_ckpt,
            active_tx,
        )
    }
}

fn normalize_endpoint_addr(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return trimmed.to_string();
    }
    if trimmed.starts_with('[') {
        if trimmed.contains("]:") {
            return trimmed.to_string();
        }
        return format!("{trimmed}:{}", anything_protocol::DEFAULT_LISTEN_PORT);
    }
    if trimmed.matches(':').count() == 1 {
        return trimmed.to_string();
    }
    if trimmed.contains(':') {
        // Bare IPv6 literal without brackets
        return format!("[{trimmed}]:{}", anything_protocol::DEFAULT_LISTEN_PORT);
    }
    format!("{trimmed}:{}", anything_protocol::DEFAULT_LISTEN_PORT)
}

#[cfg(target_os = "windows")]
fn apply_start_on_boot(enabled: bool) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let val = format!("\"{}\"", exe.to_string_lossy());
    if enabled {
        let _ = std::process::Command::new("reg")
            .args([
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "AnythingShare",
                "/t",
                "REG_SZ",
                "/d",
                &val,
                "/f",
            ])
            .output();
    } else {
        let _ = std::process::Command::new("reg")
            .args([
                "delete",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "AnythingShare",
                "/f",
            ])
            .output();
    }
}

#[cfg(not(target_os = "windows"))]
fn apply_start_on_boot(_enabled: bool) {}

#[cfg(target_os = "windows")]
pub fn check_windows_firewall() -> FirewallStatus {
    let exe_path = std::env::current_exe()
        .map(|p| {
            let s = p.to_string_lossy().to_string();
            s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
        })
        .unwrap_or_default();
    let out = std::process::Command::new("netsh")
        .args([
            "advfirewall",
            "firewall",
            "show",
            "rule",
            "name=Anything Universal Share",
            "verbose",
        ])
        .output();
    match out {
        Ok(o) if o.status.success() => {
            let txt = String::from_utf8_lossy(&o.stdout);
            let allowed = txt.contains("Enabled:")
                && txt.contains("Yes")
                && (exe_path.is_empty()
                    || txt
                        .to_ascii_lowercase()
                        .contains(&exe_path.to_ascii_lowercase()));
            FirewallStatus {
                supported: true,
                allowed,
                exe_path,
                details: if allowed {
                    "Windows Firewall allows incoming transfers & browser portal.".into()
                } else {
                    "Click Fix Firewall Now to update rule for this app location.".into()
                },
            }
        }
        _ => FirewallStatus {
            supported: true,
            allowed: false,
            exe_path,
            details: "No inbound rule found for Anything (ports 48720-48724). Click Fix Firewall Now.".into(),
        },
    }
}

#[cfg(not(target_os = "windows"))]
pub fn check_windows_firewall() -> FirewallStatus {
    FirewallStatus {
        supported: false,
        allowed: true,
        exe_path: String::new(),
        details: "Firewall check not required on this OS.".into(),
    }
}

#[cfg(target_os = "windows")]
pub fn allow_windows_firewall() -> Result<FirewallStatus, CoreError> {
    let exe = std::env::current_exe()?;
    let raw_exe = exe.to_string_lossy().to_string();
    let exe_str = raw_exe.strip_prefix(r"\\?\").unwrap_or(&raw_exe).to_string();
    let bat_path = std::env::temp_dir().join("anything_firewall_setup.cmd");
    let bat_contents = format!(
        "@echo off\r\n\
         netsh advfirewall firewall delete rule name=\"Anything Universal Share\" >nul 2>&1\r\n\
         netsh advfirewall firewall delete rule name=\"Anything Ports\" >nul 2>&1\r\n\
         netsh advfirewall firewall delete rule name=\"Anything Ports UDP\" >nul 2>&1\r\n\
         netsh advfirewall firewall add rule name=\"Anything Universal Share\" dir=in action=allow program=\"{exe_str}\" enable=yes profile=any >nul\r\n\
         netsh advfirewall firewall add rule name=\"Anything Ports\" dir=in action=allow protocol=TCP localport=48720,48722,48723,48724 enable=yes profile=any >nul\r\n\
         netsh advfirewall firewall add rule name=\"Anything Ports UDP\" dir=in action=allow protocol=UDP localport=48721 enable=yes profile=any >nul\r\n"
    );
    std::fs::write(&bat_path, bat_contents)?;
    let bat_str = bat_path.to_string_lossy().to_string();
    let ps_cmd = format!(
        "Start-Process -FilePath 'cmd.exe' -Verb RunAs -WindowStyle Hidden -Wait -ArgumentList '/c','{}'",
        bat_str.replace('\'', "''")
    );
    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
        .status();
    let _ = std::fs::remove_file(&bat_path);
    let status = status?;
    if !status.success() {
        return Err(CoreError::PermissionDenied(
            "Windows Firewall elevation prompt was canceled or failed".into(),
        ));
    }
    Ok(check_windows_firewall())
}

#[cfg(not(target_os = "windows"))]
pub fn allow_windows_firewall() -> Result<FirewallStatus, CoreError> {
    Ok(check_windows_firewall())
}
