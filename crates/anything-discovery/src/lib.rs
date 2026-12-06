//! Multi-mechanism local device discovery (mDNS/DNS-SD + UDP LAN beacon fallback + QR/manual pairing).

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use if_addrs::IfAddr;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use anything_device::{DeviceManager, DeviceRecord, EndpointSource};
use anything_protocol::{
    parse_pairing_uri, DeviceAnnouncement, DeviceCapabilities, PairingPayload, Platform,
    DEFAULT_DISCOVERY_UDP_PORT, MDNS_SERVICE_TYPE, PROTOCOL_VERSION,
};

#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    #[error("protocol error: {0}")]
    Protocol(#[from] anything_protocol::ProtocolError),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("mDNS error: {0}")]
    Mdns(String),
}

#[derive(Debug, Clone)]
pub struct DiscoveryConfig {
    pub enable_mdns: bool,
    pub enable_udp_beacon: bool,
    pub udp_beacon_port: u16,
    pub beacon_interval: Duration,
    pub stale_after_ms: i64,
    pub expire_after_ms: i64,
    /// Optional session scope tag: when set, beacons from other session tags are ignored.
    pub session_scope: Option<String>,
}

impl Default for DiscoveryConfig {
    fn default() -> Self {
        Self {
            enable_mdns: true,
            enable_udp_beacon: true,
            udp_beacon_port: DEFAULT_DISCOVERY_UDP_PORT,
            beacon_interval: Duration::from_secs(2),
            stale_after_ms: 10_000,
            expire_after_ms: 25_000,
            session_scope: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum DiscoveryEvent {
    DeviceDiscovered(DeviceRecord),
    DeviceLost(String),
    Notice(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UdpBeaconPacket {
    magic: String,
    scope: Option<String>,
    announcement: DeviceAnnouncement,
    addrs: Vec<String>,
}

/// Manages local mDNS/DNS-SD discovery, UDP LAN broadcast fallback, and QR/manual registration.
pub struct DiscoveryEngine {
    device_manager: DeviceManager,
    local_announcement: DeviceAnnouncement,
    config: DiscoveryConfig,
    events_tx: broadcast::Sender<DiscoveryEvent>,
    cancel: CancellationToken,
}

impl DiscoveryEngine {
    pub fn new(
        device_manager: DeviceManager,
        local_announcement: DeviceAnnouncement,
        config: DiscoveryConfig,
    ) -> Self {
        let (events_tx, _) = broadcast::channel(128);
        Self {
            device_manager,
            local_announcement,
            config,
            events_tx,
            cancel: CancellationToken::new(),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DiscoveryEvent> {
        self.events_tx.subscribe()
    }

    pub fn device_manager(&self) -> &DeviceManager {
        &self.device_manager
    }

    /// Registers a peer directly from a scanned/pasted `anything://pair?...` QR URI.
    pub fn register_qr_uri(&self, uri: &str) -> Result<PairingPayload, DiscoveryError> {
        let payload = parse_pairing_uri(uri)?;
        if let Some(rec) = self.device_manager.upsert_pairing_payload(&payload) {
            let _ = self.events_tx.send(DiscoveryEvent::DeviceDiscovered(rec));
        }
        Ok(payload)
    }

    /// Manually registers a peer IP/port endpoint when multicast discovery is blocked.
    pub fn register_manual_endpoint(
        &self,
        device_id: impl Into<String>,
        display_name: impl Into<String>,
        platform: Platform,
        addr: String,
    ) -> DeviceRecord {
        let ann = DeviceAnnouncement {
            protocol_version: PROTOCOL_VERSION,
            device_id: device_id.into(),
            display_name: display_name.into(),
            platform,
            listen_port: addr
                .rsplit(':')
                .next()
                .and_then(|p| p.parse::<u16>().ok())
                .unwrap_or(anything_protocol::DEFAULT_LISTEN_PORT),
            fingerprint_short: "MANUAL-PAIR".into(),
            capabilities: DeviceCapabilities::default(),
        };
        let rec = self
            .device_manager
            .upsert_discovery(&ann, vec![addr], EndpointSource::Manual)
            .expect("manual device id differs from local");
        let _ = self
            .events_tx
            .send(DiscoveryEvent::DeviceDiscovered(rec.clone()));
        rec
    }

    /// Starts background mDNS + UDP LAN beacon + expiry tasks.
    pub async fn start(self: &Arc<Self>) -> Result<(), DiscoveryError> {
        if self.config.enable_mdns {
            if let Err(err) = self.spawn_mdns_tasks() {
                warn!("mDNS unavailable, continuing with UDP/QR fallback: {err}");
                let _ = self
                    .events_tx
                    .send(DiscoveryEvent::Notice(format!("mDNS fallback active: {err}")));
            }
        }

        if self.config.enable_udp_beacon {
            self.spawn_udp_beacon_tasks().await?;
        }

        self.spawn_expiry_task();
        Ok(())
    }

    pub fn shutdown(&self) {
        self.cancel.cancel();
    }

    /// Re-announces this device immediately over UDP beacon and emits a refresh notice.
    pub async fn refresh_now(&self) -> Result<(), DiscoveryError> {
        if self.config.enable_udp_beacon {
            let routes = local_ipv4_routes(self.local_announcement.listen_port);
            let local_addrs: Vec<String> = routes.iter().map(|r| r.endpoint.clone()).collect();
            let pkt = UdpBeaconPacket {
                magic: "ANY1_BEACON".into(),
                scope: self.config.session_scope.clone(),
                announcement: self.local_announcement.clone(),
                addrs: local_addrs,
            };
            if let Ok(bytes) = serde_json::to_vec(&pkt) {
                broadcast_beacon_packet(&bytes, &routes, self.config.udp_beacon_port).await;
            }
        }
        let _ = self.events_tx.send(DiscoveryEvent::Notice("Discovery refreshed".into()));
        Ok(())
    }

    fn spawn_mdns_tasks(self: &Arc<Self>) -> Result<(), DiscoveryError> {
        let daemon = ServiceDaemon::new().map_err(|e| DiscoveryError::Mdns(e.to_string()))?;

        let mut props = HashMap::new();
        props.insert("v".to_string(), PROTOCOL_VERSION.to_string());
        props.insert("id".to_string(), self.local_announcement.device_id.clone());
        props.insert("fp".to_string(), self.local_announcement.fingerprint_short.clone());
        props.insert(
            "plat".to_string(),
            self.local_announcement.platform.as_str().to_string(),
        );
        props.insert("name".to_string(), self.local_announcement.display_name.clone());
        let ips_csv = local_ipv4_routes(self.local_announcement.listen_port)
            .into_iter()
            .filter(|r| r.priority < 4)
            .map(|r| r.endpoint)
            .collect::<Vec<_>>()
            .join(",");
        if !ips_csv.is_empty() {
            props.insert("ips".to_string(), ips_csv);
        }
        if let Some(scope) = &self.config.session_scope {
            props.insert("scope".to_string(), scope.clone());
        }

        let short_id = &self.local_announcement.device_id[..8.min(self.local_announcement.device_id.len())];
        let instance_name = format!("anything-{short_id}");
        let host_name = format!("anything-{short_id}.local.");
        let service_info = ServiceInfo::new(
            MDNS_SERVICE_TYPE,
            &instance_name,
            &host_name,
            "",
            self.local_announcement.listen_port,
            props,
        )
        .map_err(|e| DiscoveryError::Mdns(e.to_string()))?
        .enable_addr_auto();

        let fullname = service_info.get_fullname().to_string();
        daemon
            .register(service_info)
            .map_err(|e| DiscoveryError::Mdns(e.to_string()))?;

        let rx = daemon
            .browse(MDNS_SERVICE_TYPE)
            .map_err(|e| DiscoveryError::Mdns(e.to_string()))?;

        let engine = Arc::clone(self);
        let cancel = self.cancel.clone();
        std::thread::Builder::new()
            .name("anything-mdns-listener".into())
            .spawn(move || {
                loop {
                    if cancel.is_cancelled() {
                        break;
                    }
                    match rx.recv_timeout(Duration::from_millis(250)) {
                        Ok(ServiceEvent::ServiceResolved(info)) => {
                            let props = info.get_properties();
                            let Some(dev_id) = info.get_property_val_str("id") else {
                                continue;
                            };
                            if let Some(expected_scope) = &engine.config.session_scope {
                                if info.get_property_val_str("scope") != Some(expected_scope.as_str()) {
                                    continue;
                                }
                            }
                            let name = info
                                .get_property_val_str("name")
                                .unwrap_or("Anything Peer")
                                .to_string();
                            let plat = info
                                .get_property_val_str("plat")
                                .map(Platform::from_str_lossy)
                                .unwrap_or(Platform::Unknown);
                            let fp = props
                                .get_property_val_str("fp")
                                .unwrap_or("")
                                .to_string();
                            let port = info.get_port();
                            let mut addrs: Vec<String> = info
                                .get_addresses_v4()
                                .into_iter()
                                .filter(|ip| !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local())
                                .map(|ip| format!("{ip}:{port}"))
                                .collect();
                            if let Some(ips_csv) = info.get_property_val_str("ips") {
                                for ep in ips_csv.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
                                    if !addrs.iter().any(|existing| existing == ep) {
                                        addrs.push(ep.to_string());
                                    }
                                }
                            }
                            if addrs.is_empty() {
                                continue;
                            }
                            let ann = DeviceAnnouncement {
                                protocol_version: PROTOCOL_VERSION,
                                device_id: dev_id.to_string(),
                                display_name: name,
                                platform: plat,
                                listen_port: port,
                                fingerprint_short: fp,
                                capabilities: DeviceCapabilities::default(),
                            };
                            if let Some(rec) = engine.device_manager.upsert_discovery(
                                &ann,
                                addrs,
                                EndpointSource::Mdns,
                            ) {
                                let _ = engine.events_tx.send(DiscoveryEvent::DeviceDiscovered(rec));
                            }
                        }
                        Ok(ServiceEvent::ServiceRemoved(_, name)) => {
                            debug!("mDNS service removed: {name}");
                        }
                        Ok(_) => {}
                        Err(mdns_sd::RecvTimeoutError::Timeout) => {}
                        Err(mdns_sd::RecvTimeoutError::Disconnected) => break,
                    }
                }
                let _ = daemon.unregister(&fullname);
                let _ = daemon.shutdown();
            })
            .map_err(DiscoveryError::Io)?;

        Ok(())
    }

    async fn spawn_udp_beacon_tasks(self: &Arc<Self>) -> Result<(), DiscoveryError> {
        let port = self.config.udp_beacon_port;
        let bind_addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port));

        let recv_sock = match UdpSocket::bind(bind_addr).await {
            Ok(sock) => {
                let _ = sock.set_broadcast(true);
                Some(Arc::new(sock))
            }
            Err(e) => {
                warn!("UDP beacon port {port} bind failed ({e}); using ephemeral sender only");
                None
            }
        };

        let send_sock = Arc::new(
            UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))).await?,
        );
        send_sock.set_broadcast(true)?;

        if let Some(rx_sock) = recv_sock {
            let engine = Arc::clone(self);
            let cancel = self.cancel.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                loop {
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        res = rx_sock.recv_from(&mut buf) => {
                            match res {
                                Ok((len, src_addr)) => {
                                    if let Ok(pkt) = serde_json::from_slice::<UdpBeaconPacket>(&buf[..len]) {
                                        if pkt.magic != "ANY1_BEACON" {
                                            continue;
                                        }
                                        if engine.config.session_scope.is_some() && pkt.scope != engine.config.session_scope {
                                            continue;
                                        }
                                        let mut addrs = pkt.addrs;
                                        let fallback_addr = format!("{}:{}", src_addr.ip(), pkt.announcement.listen_port);
                                        if !addrs.contains(&fallback_addr) {
                                            addrs.push(fallback_addr);
                                        }
                                        if let Some(rec) = engine.device_manager.upsert_discovery(
                                            &pkt.announcement,
                                            addrs,
                                            EndpointSource::UdpBeacon,
                                        ) {
                                            let _ = engine.events_tx.send(DiscoveryEvent::DeviceDiscovered(rec));
                                        }
                                    }
                                }
                                Err(e) => {
                                    debug!("UDP beacon recv error: {e}");
                                    tokio::time::sleep(Duration::from_millis(200)).await;
                                }
                            }
                        }
                    }
                }
            });
        }

        let engine = Arc::clone(self);
        let cancel = self.cancel.clone();
        let interval_dur = self.config.beacon_interval;
        tokio::spawn(async move {
            let _ = &send_sock;
            let mut ticker = tokio::time::interval(interval_dur);
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        let routes = local_ipv4_routes(engine.local_announcement.listen_port);
                        let local_addrs: Vec<String> = routes.iter().map(|r| r.endpoint.clone()).collect();
                        let pkt = UdpBeaconPacket {
                            magic: "ANY1_BEACON".into(),
                            scope: engine.config.session_scope.clone(),
                            announcement: engine.local_announcement.clone(),
                            addrs: local_addrs,
                        };
                        if let Ok(bytes) = serde_json::to_vec(&pkt) {
                            broadcast_beacon_packet(&bytes, &routes, port).await;
                        }
                    }
                }
            }
        });

        Ok(())
    }

    fn spawn_expiry_task(self: &Arc<Self>) {
        let engine = Arc::clone(self);
        let cancel = self.cancel.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(2));
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        let lost = engine.device_manager.expire_stale(
                            engine.config.stale_after_ms,
                            engine.config.expire_after_ms,
                        );
                        for id in lost {
                            let _ = engine.events_tx.send(DiscoveryEvent::DeviceLost(id));
                        }
                    }
                }
            }
        });
    }
}

#[derive(Debug, Clone)]
struct LocalIpv4Route {
    local_ip: Ipv4Addr,
    broadcast_ip: Ipv4Addr,
    endpoint: String,
    priority: u8,
}

fn is_likely_virtual_iface(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("vethernet")
        || lower.contains("wsl")
        || lower.contains("hyper-v")
        || lower.contains("docker")
        || lower.contains("virtualbox")
        || lower.contains("vbox")
        || lower.contains("vmware")
        || lower.contains("loopback")
}

fn iface_priority(name: &str, ip: Ipv4Addr) -> u8 {
    let lower = name.to_ascii_lowercase();
    if is_likely_virtual_iface(name) {
        return 4;
    }
    if lower.contains("wi-fi") || lower.contains("wifi") || lower.contains("wlan") {
        return 0;
    }
    let o = ip.octets();
    if o[0] == 10 || (o[0] == 192 && o[1] == 168) || (o[0] == 172 && (16..=31).contains(&o[1])) {
        return 1;
    }
    if o[0] == 100 && (64..=127).contains(&o[1]) {
        return 2;
    }
    3
}

fn local_ipv4_routes(port: u16) -> Vec<LocalIpv4Route> {
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut routes = Vec::new();
    for iface in ifaces {
        if iface.is_loopback() {
            continue;
        }
        if let IfAddr::V4(v4_if) = iface.addr {
            let v4 = v4_if.ip;
            if v4.is_link_local() || v4.is_unspecified() || v4.is_loopback() {
                continue;
            }
            let mask_u32 = u32::from(v4_if.netmask);
            let bcast = v4_if.broadcast.unwrap_or_else(|| {
                if mask_u32 != 0 {
                    Ipv4Addr::from(u32::from(v4) | !mask_u32)
                } else {
                    let o = v4.octets();
                    Ipv4Addr::new(o[0], o[1], o[2], 255)
                }
            });
            let endpoint = format!("{v4}:{port}");
            if !routes.iter().any(|r: &LocalIpv4Route| r.endpoint == endpoint) {
                routes.push(LocalIpv4Route {
                    local_ip: v4,
                    broadcast_ip: bcast,
                    endpoint,
                    priority: iface_priority(&iface.name, v4),
                });
            }
        }
    }
    routes.sort_by_key(|r| r.priority);
    routes
}

async fn broadcast_beacon_packet(bytes: &[u8], routes: &[LocalIpv4Route], port: u16) {
    // Directed subnet broadcast bound per interface so multi-homed Windows/Linux hosts
    // reach Wi-Fi/hotspot peers even when Ethernet/WSL adapters have lower metrics.
    for route in routes {
        if route.priority >= 4 {
            continue;
        }
        if let Ok(sock) = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(route.local_ip, 0))).await {
            let _ = sock.set_broadcast(true);
            let subnet_target = SocketAddr::V4(SocketAddrV4::new(route.broadcast_ip, port));
            let _ = sock.send_to(bytes, subnet_target).await;
            let global_target = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, port));
            let _ = sock.send_to(bytes, global_target).await;
        }
    }
    if let Ok(fallback_sock) = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))).await {
        let _ = fallback_sock.set_broadcast(true);
        let target = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, port));
        let _ = fallback_sock.send_to(bytes, target).await;
    }
}

/// Enumerates non-loopback local IPv4 interface endpoints sorted by LAN reachability.
pub fn local_ipv4_addrs(port: u16) -> Vec<String> {
    local_ipv4_routes(port)
        .into_iter()
        .map(|r| r.endpoint)
        .collect()
}
