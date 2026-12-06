use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use anything_protocol::Platform;

use crate::{derive_device_id, SecurityError};

/// Persisted trust policy for an authenticated remote device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedDevice {
    pub device_id: String,
    pub ed25519_pk_hex: String,
    pub display_name: String,
    pub platform: Platform,
    pub trusted_at_unix_ms: i64,
    pub last_connected_unix_ms: Option<i64>,
    /// Explicit opt-in only; false by default.
    pub auto_accept_transfers: bool,
    /// Explicit opt-in only; false by default.
    pub allow_clipboard: bool,
    /// Remote file browsing is disabled by default and never silently granted.
    pub allow_remote_browse: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeerTrustStatus {
    Trusted(TrustedDevice),
    Unknown,
    KeyMismatch {
        expected_pk_hex: String,
        actual_pk_hex: String,
    },
}

#[derive(Serialize, Deserialize, Default)]
struct PersistedTrustFile {
    version: u16,
    devices: Vec<TrustedDevice>,
}

/// Manages explicitly trusted peers, key-pinning verification, and trust revocation.
#[derive(Clone)]
pub struct TrustStore {
    inner: Arc<RwLock<TrustState>>,
}

struct TrustState {
    path: Option<PathBuf>,
    devices: HashMap<String, TrustedDevice>,
}

impl Default for TrustStore {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl TrustStore {
    pub fn in_memory() -> Self {
        Self {
            inner: Arc::new(RwLock::new(TrustState {
                path: None,
                devices: HashMap::new(),
            })),
        }
    }

    pub fn load_or_create(path: &Path) -> Result<Self, SecurityError> {
        let mut devices = HashMap::new();
        if path.exists() {
            let raw = fs::read_to_string(path)?;
            if !raw.trim().is_empty() {
                let parsed: PersistedTrustFile = serde_json::from_str(&raw)?;
                for dev in parsed.devices {
                    devices.insert(dev.device_id.clone(), dev);
                }
            }
        }
        let store = Self {
            inner: Arc::new(RwLock::new(TrustState {
                path: Some(path.to_path_buf()),
                devices,
            })),
        };
        if !path.exists() {
            store.persist()?;
        }
        Ok(store)
    }

    pub fn trust_device(
        &self,
        ed25519_pk: &[u8; 32],
        display_name: &str,
        platform: Platform,
    ) -> Result<TrustedDevice, SecurityError> {
        let device_id = derive_device_id(ed25519_pk);
        let pk_hex = hex::encode(ed25519_pk);
        let now_ms = Utc::now().timestamp_millis();

        let record = {
            let mut guard = self.inner.write().expect("trust store poisoned");
            if let Some(existing) = guard.devices.get(&device_id) {
                if existing.ed25519_pk_hex != pk_hex {
                    return Err(SecurityError::KeyMismatch { device_id });
                }
            }
            let existing = guard.devices.get(&device_id).cloned();
            let dev = TrustedDevice {
                device_id: device_id.clone(),
                ed25519_pk_hex: pk_hex,
                display_name: display_name.to_string(),
                platform,
                trusted_at_unix_ms: existing.as_ref().map(|e| e.trusted_at_unix_ms).unwrap_or(now_ms),
                last_connected_unix_ms: Some(now_ms),
                auto_accept_transfers: existing
                    .as_ref()
                    .map(|e| e.auto_accept_transfers)
                    .unwrap_or(false),
                allow_clipboard: existing.as_ref().map(|e| e.allow_clipboard).unwrap_or(false),
                allow_remote_browse: existing
                    .as_ref()
                    .map(|e| e.allow_remote_browse)
                    .unwrap_or(false),
            };
            guard.devices.insert(device_id, dev.clone());
            dev
        };
        self.persist()?;
        Ok(record)
    }

    pub fn update_permissions(
        &self,
        device_id: &str,
        auto_accept_transfers: Option<bool>,
        allow_clipboard: Option<bool>,
        allow_remote_browse: Option<bool>,
    ) -> Result<Option<TrustedDevice>, SecurityError> {
        let updated = {
            let mut guard = self.inner.write().expect("trust store poisoned");
            let Some(dev) = guard.devices.get_mut(device_id) else {
                return Ok(None);
            };
            if let Some(v) = auto_accept_transfers {
                dev.auto_accept_transfers = v;
            }
            if let Some(v) = allow_clipboard {
                dev.allow_clipboard = v;
            }
            if let Some(v) = allow_remote_browse {
                dev.allow_remote_browse = v;
            }
            Some(dev.clone())
        };
        self.persist()?;
        Ok(updated)
    }

    pub fn mark_connected(&self, device_id: &str) -> Result<(), SecurityError> {
        {
            let mut guard = self.inner.write().expect("trust store poisoned");
            if let Some(dev) = guard.devices.get_mut(device_id) {
                dev.last_connected_unix_ms = Some(Utc::now().timestamp_millis());
            } else {
                return Ok(());
            }
        }
        self.persist()
    }

    pub fn revoke_device(&self, device_id: &str) -> Result<bool, SecurityError> {
        let removed = {
            let mut guard = self.inner.write().expect("trust store poisoned");
            guard.devices.remove(device_id).is_some()
        };
        if removed {
            self.persist()?;
        }
        Ok(removed)
    }

    pub fn verify_peer(&self, ed25519_pk: &[u8; 32]) -> PeerTrustStatus {
        let device_id = derive_device_id(ed25519_pk);
        let pk_hex = hex::encode(ed25519_pk);
        let guard = self.inner.read().expect("trust store poisoned");
        match guard.devices.get(&device_id) {
            None => PeerTrustStatus::Unknown,
            Some(dev) if dev.ed25519_pk_hex == pk_hex => PeerTrustStatus::Trusted(dev.clone()),
            Some(dev) => PeerTrustStatus::KeyMismatch {
                expected_pk_hex: dev.ed25519_pk_hex.clone(),
                actual_pk_hex: pk_hex,
            },
        }
    }

    pub fn get(&self, device_id: &str) -> Option<TrustedDevice> {
        self.inner
            .read()
            .expect("trust store poisoned")
            .devices
            .get(device_id)
            .cloned()
    }

    pub fn list(&self) -> Vec<TrustedDevice> {
        let mut list: Vec<_> = self
            .inner
            .read()
            .expect("trust store poisoned")
            .devices
            .values()
            .cloned()
            .collect();
        list.sort_by(|a, b| a.display_name.cmp(&b.display_name));
        list
    }

    fn persist(&self) -> Result<(), SecurityError> {
        let (path, devices) = {
            let guard = self.inner.read().expect("trust store poisoned");
            let Some(path) = guard.path.clone() else {
                return Ok(());
            };
            let list: Vec<TrustedDevice> = guard.devices.values().cloned().collect();
            (path, list)
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = PersistedTrustFile {
            version: 1,
            devices,
        };
        let json = serde_json::to_string_pretty(&payload)?;
        let tmp = path.with_extension("trust.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}
