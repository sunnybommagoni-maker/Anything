use serde::{Deserialize, Serialize};

use anything_protocol::{DeviceCapabilities, Platform};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformCapabilitiesSummary {
    pub platform: Platform,
    pub os_arch: String,
    pub supports_mdns: bool,
    pub supports_udp_beacon: bool,
    pub supports_direct_tcp: bool,
    pub supports_folder_drag_drop: bool,
    pub supports_background_daemon: bool,
    pub documented_limitations: Vec<String>,
}

pub struct PlatformAdapter;

impl PlatformAdapter {
    pub fn current_platform() -> Platform {
        Platform::current()
    }

    pub fn default_device_name() -> String {
        std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Anything-{}", Platform::current().as_str()))
    }

    pub fn device_capabilities() -> DeviceCapabilities {
        DeviceCapabilities::default()
    }

    pub fn capabilities_summary() -> PlatformCapabilitiesSummary {
        let platform = Platform::current();
        let mut limitations = Vec::new();
        if platform == Platform::Windows {
            limitations.push(
                "Windows Defender Firewall may prompt on first LAN/mDNS transfer; QR pairing & relay fallback remain available."
                    .into(),
            );
        }
        PlatformCapabilitiesSummary {
            platform,
            os_arch: std::env::consts::ARCH.to_string(),
            supports_mdns: true,
            supports_udp_beacon: true,
            supports_direct_tcp: true,
            supports_folder_drag_drop: true,
            supports_background_daemon: true,
            documented_limitations: limitations,
        }
    }
}
