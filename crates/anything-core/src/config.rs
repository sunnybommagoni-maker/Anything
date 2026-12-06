use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use anything_protocol::{
    ConflictPolicy, DEFAULT_CHUNK_SIZE, DEFAULT_DISCOVERY_UDP_PORT, DEFAULT_LISTEN_PORT,
};

use crate::{fs_adapter::FileSystemAdapter, platform::PlatformAdapter, CoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

fn default_true() -> bool {
    true
}

fn default_web_portal_port() -> u16 {
    48724
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnythingConfig {
    pub data_dir: PathBuf,
    pub device_name: String,
    pub download_dir: PathBuf,
    pub listen_port: u16,
    pub udp_discovery_port: u16,
    #[serde(default = "default_true")]
    pub enable_mdns: bool,
    #[serde(default = "default_true")]
    pub enable_udp_beacon: bool,
    #[serde(default = "default_true")]
    pub enable_web_portal: bool,
    #[serde(default = "default_web_portal_port")]
    pub web_portal_port: u16,
    #[serde(default = "default_true")]
    pub enable_upnp: bool,
    #[serde(default)]
    pub host_personal_relay: bool,
    #[serde(default)]
    pub relay_url: Option<String>,
    #[serde(default)]
    pub signaling_url: Option<String>,
    #[serde(default)]
    pub auto_accept_trusted: bool,
    #[serde(default)]
    pub allow_clipboard_from_trusted: bool,
    /// Explicitly disabled by default; remote browsing requires explicit per-folder opt-in.
    #[serde(default)]
    pub remote_browse_enabled: bool,
    #[serde(default)]
    pub conflict_policy: ConflictPolicy,
    pub chunk_size: usize,
    pub max_concurrent_transfers: usize,
    #[serde(default = "default_true")]
    pub notifications_enabled: bool,
    #[serde(default)]
    pub start_on_boot: bool,
    #[serde(default)]
    pub theme: ThemePreference,
    #[serde(default)]
    pub session_scope: Option<String>,
}

impl AnythingConfig {
    pub fn default_for_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        let data_dir = data_dir.into();
        Self {
            data_dir,
            device_name: PlatformAdapter::default_device_name(),
            download_dir: FileSystemAdapter::default_download_dir(),
            listen_port: DEFAULT_LISTEN_PORT,
            udp_discovery_port: DEFAULT_DISCOVERY_UDP_PORT,
            enable_mdns: true,
            enable_udp_beacon: true,
            enable_web_portal: true,
            web_portal_port: default_web_portal_port(),
            enable_upnp: true,
            host_personal_relay: false,
            relay_url: None,
            signaling_url: None,
            auto_accept_trusted: false,
            allow_clipboard_from_trusted: false,
            remote_browse_enabled: false,
            conflict_policy: ConflictPolicy::Rename,
            chunk_size: DEFAULT_CHUNK_SIZE,
            max_concurrent_transfers: 3,
            notifications_enabled: true,
            start_on_boot: false,
            theme: ThemePreference::System,
            session_scope: None,
        }
    }

    pub fn load_or_create(data_dir: &Path) -> Result<Self, CoreError> {
        fs::create_dir_all(data_dir)?;
        let path = data_dir.join("config.json");
        if path.exists() {
            let raw = fs::read_to_string(&path)?;
            if let Ok(mut parsed) = serde_json::from_str::<AnythingConfig>(&raw) {
                parsed.data_dir = data_dir.to_path_buf();
                return Ok(parsed);
            }
        }
        let cfg = Self::default_for_data_dir(data_dir);
        cfg.save()?;
        Ok(cfg)
    }

    pub fn save(&self) -> Result<(), CoreError> {
        fs::create_dir_all(&self.data_dir)?;
        let path = self.data_dir.join("config.json");
        let tmp = self.data_dir.join("config.json.tmp");
        let json = serde_json::to_string_pretty(self).map_err(|e| CoreError::InvalidConfig(e.to_string()))?;
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}
