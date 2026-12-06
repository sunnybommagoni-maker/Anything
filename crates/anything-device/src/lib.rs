//! Device model, endpoint deduplication, trust synchronization, and status lifecycle.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use anything_protocol::{DeviceAnnouncement, DeviceCapabilities, PairingPayload, Platform};
use anything_security::TrustStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceStatus {
    Offline,
    Discovered,
    Connecting,
    Connected,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndpointSource {
    Mdns = 1,
    UdpBeacon = 2,
    QrPairing = 3,
    Manual = 4,
    Relay = 5,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointCandidate {
    pub addr: String,
    pub source: EndpointSource,
    pub last_seen_unix_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceRecord {
    pub device_id: String,
    pub display_name: String,
    pub platform: Platform,
    pub fingerprint_short: String,
    pub fingerprint_hex: Option<String>,
    pub capabilities: DeviceCapabilities,
    pub status: DeviceStatus,
    pub trusted: bool,
    pub auto_accept_transfers: bool,
    pub allow_clipboard: bool,
    pub allow_remote_browse: bool,
    pub endpoints: Vec<EndpointCandidate>,
    pub relay_url: Option<String>,
    pub last_seen_unix_ms: i64,
    pub last_connected_unix_ms: Option<i64>,
    pub rtt_ms: Option<u32>,
}

/// Deduplicated, thread-safe registry of discovered, paired, connected, and trusted devices.
#[derive(Clone)]
pub struct DeviceManager {
    local_device_id: String,
    trust_store: TrustStore,
    inner: Arc<RwLock<HashMap<String, DeviceRecord>>>,
}

impl DeviceManager {
    pub fn new(local_device_id: impl Into<String>, trust_store: TrustStore) -> Self {
        let manager = Self {
            local_device_id: local_device_id.into(),
            trust_store,
            inner: Arc::new(RwLock::new(HashMap::new())),
        };
        manager.sync_trusted_devices();
        manager
    }

    pub fn local_device_id(&self) -> &str {
        &self.local_device_id
    }

    /// Ensures all trusted devices appear in the registry even when offline.
    pub fn sync_trusted_devices(&self) {
        let trusted = self.trust_store.list();
        let mut guard = self.inner.write().expect("device manager lock poisoned");
        for dev in trusted {
            if dev.device_id == self.local_device_id {
                continue;
            }
            let entry = guard.entry(dev.device_id.clone()).or_insert_with(|| DeviceRecord {
                device_id: dev.device_id.clone(),
                display_name: dev.display_name.clone(),
                platform: dev.platform,
                fingerprint_short: format_short_from_hex(&dev.ed25519_pk_hex),
                fingerprint_hex: None,
                capabilities: DeviceCapabilities::default(),
                status: DeviceStatus::Offline,
                trusted: true,
                auto_accept_transfers: dev.auto_accept_transfers,
                allow_clipboard: dev.allow_clipboard,
                allow_remote_browse: dev.allow_remote_browse,
                endpoints: Vec::new(),
                relay_url: None,
                last_seen_unix_ms: dev.last_connected_unix_ms.unwrap_or(dev.trusted_at_unix_ms),
                last_connected_unix_ms: dev.last_connected_unix_ms,
                rtt_ms: None,
            });
            entry.trusted = true;
            entry.auto_accept_transfers = dev.auto_accept_transfers;
            entry.allow_clipboard = dev.allow_clipboard;
            entry.allow_remote_browse = dev.allow_remote_browse;
            entry.last_connected_unix_ms = dev.last_connected_unix_ms;
        }
    }

    /// Upserts a local discovery announcement without duplicating by `device_id`.
    /// Returns `None` if the announcement belongs to this local device.
    pub fn upsert_discovery(
        &self,
        announcement: &DeviceAnnouncement,
        addrs: Vec<String>,
        source: EndpointSource,
    ) -> Option<DeviceRecord> {
        if announcement.device_id == self.local_device_id {
            return None;
        }
        let now_ms = Utc::now().timestamp_millis();
        let trusted_info = self.trust_store.get(&announcement.device_id);
        let mut guard = self.inner.write().expect("device manager lock poisoned");
        let rec = guard
            .entry(announcement.device_id.clone())
            .or_insert_with(|| DeviceRecord {
                device_id: announcement.device_id.clone(),
                display_name: announcement.display_name.clone(),
                platform: announcement.platform,
                fingerprint_short: announcement.fingerprint_short.clone(),
                fingerprint_hex: None,
                capabilities: announcement.capabilities.clone(),
                status: DeviceStatus::Discovered,
                trusted: trusted_info.is_some(),
                auto_accept_transfers: trusted_info
                    .as_ref()
                    .map(|t| t.auto_accept_transfers)
                    .unwrap_or(false),
                allow_clipboard: trusted_info
                    .as_ref()
                    .map(|t| t.allow_clipboard)
                    .unwrap_or(false),
                allow_remote_browse: trusted_info
                    .as_ref()
                    .map(|t| t.allow_remote_browse)
                    .unwrap_or(false),
                endpoints: Vec::new(),
                relay_url: None,
                last_seen_unix_ms: now_ms,
                last_connected_unix_ms: trusted_info.and_then(|t| t.last_connected_unix_ms),
                rtt_ms: None,
            });

        rec.display_name = announcement.display_name.clone();
        rec.platform = announcement.platform;
        rec.fingerprint_short = announcement.fingerprint_short.clone();
        rec.capabilities = announcement.capabilities.clone();
        rec.last_seen_unix_ms = now_ms;
        if matches!(rec.status, DeviceStatus::Offline | DeviceStatus::Stale) {
            rec.status = DeviceStatus::Discovered;
        }
        merge_endpoints(&mut rec.endpoints, &addrs, source, now_ms);
        Some(rec.clone())
    }

    /// Registers or updates a device discovered via QR or manual pairing payload.
    pub fn upsert_pairing_payload(&self, payload: &PairingPayload) -> Option<DeviceRecord> {
        if payload.device_id == self.local_device_id {
            return None;
        }
        let now_ms = Utc::now().timestamp_millis();
        let trusted_info = self.trust_store.get(&payload.device_id);
        let short_fp = if payload.fingerprint_hex.len() >= 16 {
            let up = payload.fingerprint_hex.to_ascii_uppercase();
            format!("{}-{}-{}-{}", &up[0..4], &up[4..8], &up[8..12], &up[12..16])
        } else {
            payload.fingerprint_hex.clone()
        };

        let mut guard = self.inner.write().expect("device manager lock poisoned");
        let rec = guard
            .entry(payload.device_id.clone())
            .or_insert_with(|| DeviceRecord {
                device_id: payload.device_id.clone(),
                display_name: payload.display_name.clone(),
                platform: payload.platform,
                fingerprint_short: short_fp.clone(),
                fingerprint_hex: Some(payload.fingerprint_hex.clone()),
                capabilities: DeviceCapabilities::default(),
                status: DeviceStatus::Discovered,
                trusted: trusted_info.is_some(),
                auto_accept_transfers: trusted_info
                    .as_ref()
                    .map(|t| t.auto_accept_transfers)
                    .unwrap_or(false),
                allow_clipboard: trusted_info
                    .as_ref()
                    .map(|t| t.allow_clipboard)
                    .unwrap_or(false),
                allow_remote_browse: trusted_info
                    .as_ref()
                    .map(|t| t.allow_remote_browse)
                    .unwrap_or(false),
                endpoints: Vec::new(),
                relay_url: payload.relay_url.clone(),
                last_seen_unix_ms: now_ms,
                last_connected_unix_ms: trusted_info.and_then(|t| t.last_connected_unix_ms),
                rtt_ms: None,
            });

        rec.display_name = payload.display_name.clone();
        rec.platform = payload.platform;
        rec.fingerprint_hex = Some(payload.fingerprint_hex.clone());
        rec.relay_url = payload.relay_url.clone().or_else(|| rec.relay_url.clone());
        rec.last_seen_unix_ms = now_ms;
        if rec.status == DeviceStatus::Offline || rec.status == DeviceStatus::Stale {
            rec.status = DeviceStatus::Discovered;
        }
        merge_endpoints(&mut rec.endpoints, &payload.addrs, EndpointSource::QrPairing, now_ms);
        Some(rec.clone())
    }

    pub fn set_status(&self, device_id: &str, status: DeviceStatus, rtt_ms: Option<u32>) {
        let now_ms = Utc::now().timestamp_millis();
        let mut guard = self.inner.write().expect("device manager lock poisoned");
        if let Some(rec) = guard.get_mut(device_id) {
            rec.status = status;
            if let Some(rtt) = rtt_ms {
                rec.rtt_ms = Some(rtt);
            }
            if status == DeviceStatus::Connected {
                rec.last_connected_unix_ms = Some(now_ms);
                rec.last_seen_unix_ms = now_ms;
            }
        }
    }

    pub fn mark_disconnected(&self, device_id: &str) {
        let mut guard = self.inner.write().expect("device manager lock poisoned");
        if let Some(rec) = guard.get_mut(device_id) {
            rec.status = if rec.endpoints.is_empty() {
                DeviceStatus::Offline
            } else {
                DeviceStatus::Discovered
            };
        }
    }

    pub fn remove_device(&self, device_id: &str) -> bool {
        let _ = self.trust_store.revoke_device(device_id);
        self.inner
            .write()
            .expect("device manager lock poisoned")
            .remove(device_id)
            .is_some()
    }

    /// Migrates manual placeholder device records (`manual-...`) into the authenticated
    /// cryptographic `real_device_id` once handshake succeeds, avoiding duplicate entries.
    pub fn migrate_manual_peer(
        &self,
        existing_id: &str,
        real_device_id: &str,
        display_name: &str,
        platform: Platform,
        fingerprint_hex: &str,
    ) {
        if existing_id == real_device_id || real_device_id == self.local_device_id {
            return;
        }
        let now_ms = Utc::now().timestamp_millis();
        let mut guard = self.inner.write().expect("device manager lock poisoned");
        let old_endpoints: Vec<String> = guard
            .remove(existing_id)
            .map(|r| r.endpoints.into_iter().map(|e| e.addr).collect())
            .unwrap_or_default();
        let trusted_info = self.trust_store.get(real_device_id);
        let short_fp = format_short_from_hex(fingerprint_hex);
        let rec = guard
            .entry(real_device_id.to_string())
            .or_insert_with(|| DeviceRecord {
                device_id: real_device_id.to_string(),
                display_name: display_name.to_string(),
                platform,
                fingerprint_short: short_fp.clone(),
                fingerprint_hex: Some(fingerprint_hex.to_string()),
                capabilities: DeviceCapabilities::default(),
                status: DeviceStatus::Discovered,
                trusted: trusted_info.is_some(),
                auto_accept_transfers: trusted_info
                    .as_ref()
                    .map(|t| t.auto_accept_transfers)
                    .unwrap_or(false),
                allow_clipboard: trusted_info
                    .as_ref()
                    .map(|t| t.allow_clipboard)
                    .unwrap_or(false),
                allow_remote_browse: trusted_info
                    .as_ref()
                    .map(|t| t.allow_remote_browse)
                    .unwrap_or(false),
                endpoints: Vec::new(),
                relay_url: None,
                last_seen_unix_ms: now_ms,
                last_connected_unix_ms: trusted_info.and_then(|t| t.last_connected_unix_ms),
                rtt_ms: None,
            });
        rec.display_name = display_name.to_string();
        rec.platform = platform;
        rec.fingerprint_short = short_fp;
        rec.fingerprint_hex = Some(fingerprint_hex.to_string());
        rec.last_seen_unix_ms = now_ms;
        merge_endpoints(&mut rec.endpoints, &old_endpoints, EndpointSource::Manual, now_ms);
    }

    /// Marks devices whose last discovery heartbeat exceeded `stale_after_ms` as `Stale`
    /// and evicts untrusted endpoints past `expire_after_ms`. Returns IDs of newly lost devices.
    pub fn expire_stale(&self, stale_after_ms: i64, expire_after_ms: i64) -> Vec<String> {
        let now_ms = Utc::now().timestamp_millis();
        let mut lost = Vec::new();
        let mut guard = self.inner.write().expect("device manager lock poisoned");
        let mut to_remove = Vec::new();

        for (id, rec) in guard.iter_mut() {
            if rec.status == DeviceStatus::Connected || rec.status == DeviceStatus::Connecting {
                continue;
            }
            rec.endpoints
                .retain(|e| now_ms - e.last_seen_unix_ms <= expire_after_ms || e.source == EndpointSource::Manual);

            let age = now_ms - rec.last_seen_unix_ms;
            if age > expire_after_ms {
                if rec.trusted {
                    if rec.status != DeviceStatus::Offline {
                        rec.status = DeviceStatus::Offline;
                        lost.push(id.clone());
                    }
                } else {
                    to_remove.push(id.clone());
                    lost.push(id.clone());
                }
            } else if age > stale_after_ms && rec.status == DeviceStatus::Discovered {
                rec.status = DeviceStatus::Stale;
            }
        }

        for id in to_remove {
            guard.remove(&id);
        }
        lost
    }

    pub fn get(&self, device_id: &str) -> Option<DeviceRecord> {
        self.sync_trusted_devices();
        self.inner
            .read()
            .expect("device manager lock poisoned")
            .get(device_id)
            .cloned()
    }

    pub fn list(&self) -> Vec<DeviceRecord> {
        self.sync_trusted_devices();
        let mut list: Vec<DeviceRecord> = self
            .inner
            .read()
            .expect("device manager lock poisoned")
            .values()
            .cloned()
            .collect();

        list.sort_by(|a, b| {
            let rank = |s: DeviceStatus| match s {
                DeviceStatus::Connected => 0,
                DeviceStatus::Connecting => 1,
                DeviceStatus::Discovered => 2,
                DeviceStatus::Stale => 3,
                DeviceStatus::Offline => 4,
            };
            rank(a.status)
                .cmp(&rank(b.status))
                .then_with(|| b.trusted.cmp(&a.trusted))
                .then_with(|| a.display_name.cmp(&b.display_name))
        });
        list
    }
}

fn merge_endpoints(
    existing: &mut Vec<EndpointCandidate>,
    addrs: &[String],
    source: EndpointSource,
    now_ms: i64,
) {
    for addr in addrs {
        let trimmed = addr.trim();
        if trimmed.is_empty() || is_non_routable_apipa(trimmed) {
            continue;
        }
        if let Some(found) = existing.iter_mut().find(|e| e.addr == trimmed) {
            found.last_seen_unix_ms = now_ms;
            if source < found.source {
                found.source = source;
            }
        } else {
            existing.push(EndpointCandidate {
                addr: trimmed.to_string(),
                source,
                last_seen_unix_ms: now_ms,
            });
        }
    }
    existing.sort_by(|a, b| {
        endpoint_addr_rank(&a.addr)
            .cmp(&endpoint_addr_rank(&b.addr))
            .then_with(|| a.source.cmp(&b.source))
            .then_with(|| a.addr.cmp(&b.addr))
    });
}

fn is_non_routable_apipa(addr: &str) -> bool {
    addr.starts_with("169.254.") || addr.starts_with("0.0.0.0:")
}

fn endpoint_addr_rank(addr: &str) -> u8 {
    let host = addr.split(':').next().unwrap_or("");
    if host.starts_with("192.168.") || host.starts_with("10.") {
        0
    } else if host.starts_with("172.") {
        // Prioritize real LAN 172.16-31 after Wi-Fi/hotspot 10/192 ranges (often virtual switches on Windows)
        2
    } else if host.starts_with("100.") {
        // Tailscale / CGNAT virtual overlay
        1
    } else if host.starts_with("127.") {
        4
    } else {
        3
    }
}

fn format_short_from_hex(pk_hex: &str) -> String {
    if pk_hex.len() >= 16 {
        let up = pk_hex.to_ascii_uppercase();
        format!("{}-{}-{}-{}", &up[0..4], &up[4..8], &up[8..12], &up[12..16])
    } else {
        pk_hex.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicates_multiple_discovery_sources_for_same_device() {
        let trust = TrustStore::in_memory();
        let mgr = DeviceManager::new("local-id", trust);
        let ann = DeviceAnnouncement {
            protocol_version: 1,
            device_id: "peer-1".into(),
            display_name: "Pixel 9".into(),
            platform: Platform::Android,
            listen_port: 48720,
            fingerprint_short: "ABCD-1234-EFGH-5678".into(),
            capabilities: DeviceCapabilities::default(),
        };

        mgr.upsert_discovery(&ann, vec!["192.168.1.40:48720".into()], EndpointSource::Mdns);
        mgr.upsert_discovery(&ann, vec!["192.168.1.40:48720".into(), "10.0.0.4:48720".into()], EndpointSource::UdpBeacon);

        let all = mgr.list();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].endpoints.len(), 2);
        // Self announcements must be filtered out
        let self_ann = DeviceAnnouncement {
            device_id: "local-id".into(),
            ..ann
        };
        assert!(mgr.upsert_discovery(&self_ann, vec!["127.0.0.1:48720".into()], EndpointSource::Mdns).is_none());
    }
}
