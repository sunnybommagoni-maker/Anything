use std::net::IpAddr;

use serde::{Deserialize, Serialize};

/// Snapshot of active host network interfaces for diagnostics and network-change detection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkInterfaceSnapshot {
    pub interfaces: Vec<InterfaceInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceInfo {
    pub name: String,
    pub ip: String,
    pub is_loopback: bool,
    pub is_private: bool,
}

/// Cross-platform network adapter enumerating local interfaces and detecting interface transitions.
#[derive(Default, Clone)]
pub struct NetworkAdapter;

impl NetworkAdapter {
    pub fn new() -> Self {
        Self
    }

    pub fn snapshot(&self) -> NetworkInterfaceSnapshot {
        let mut list = Vec::new();
        if let Ok(ifaces) = if_addrs::get_if_addrs() {
            for iface in ifaces {
                let ip = iface.ip();
                let is_private = match ip {
                    IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
                    IpAddr::V6(v6) => v6.is_loopback() || v6.is_unicast_link_local(),
                };
                let is_loopback = iface.is_loopback();
                list.push(InterfaceInfo {
                    name: iface.name,
                    ip: ip.to_string(),
                    is_loopback,
                    is_private,
                });
            }
        }
        list.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.ip.cmp(&b.ip)));
        NetworkInterfaceSnapshot { interfaces: list }
    }

    pub fn reachable_ips(&self) -> Vec<String> {
        self.snapshot()
            .interfaces
            .into_iter()
            .filter(|i| !i.is_loopback)
            .map(|i| i.ip)
            .collect()
    }
}
