use std::collections::VecDeque;
use std::sync::{Arc, RwLock};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use anything_transport::{ConnectionDiagnostics, NetworkAdapter, NetworkInterfaceSnapshot};

/// Privacy-preserving engine diagnostics snapshot (contains zero secret key material).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticsSnapshot {
    pub app_version: String,
    pub device_id: String,
    pub fingerprint_short: String,
    pub listen_addr: String,
    pub uptime_secs: u64,
    pub interfaces: NetworkInterfaceSnapshot,
    pub recent_connections: Vec<ConnectionDiagnostics>,
    pub discovery_notices: Vec<String>,
    pub pending_recovery_count: usize,
    pub active_transfer_count: usize,
}

#[derive(Clone)]
pub struct DiagnosticsSystem {
    started_at: Instant,
    net_adapter: NetworkAdapter,
    recent_connections: Arc<RwLock<VecDeque<ConnectionDiagnostics>>>,
    discovery_notices: Arc<RwLock<VecDeque<String>>>,
}

impl Default for DiagnosticsSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl DiagnosticsSystem {
    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),
            net_adapter: NetworkAdapter::new(),
            recent_connections: Arc::new(RwLock::new(VecDeque::new())),
            discovery_notices: Arc::new(RwLock::new(VecDeque::new())),
        }
    }

    pub fn record_connection(&self, diag: ConnectionDiagnostics) {
        let mut guard = self
            .recent_connections
            .write()
            .expect("diagnostics lock poisoned");
        guard.push_front(diag);
        while guard.len() > 20 {
            guard.pop_back();
        }
    }

    pub fn record_notice(&self, notice: String) {
        let mut guard = self
            .discovery_notices
            .write()
            .expect("diagnostics lock poisoned");
        guard.push_front(notice);
        while guard.len() > 30 {
            guard.pop_back();
        }
    }

    pub fn snapshot(
        &self,
        device_id: &str,
        fingerprint_short: &str,
        listen_addr: &str,
        pending_recovery_count: usize,
        active_transfer_count: usize,
    ) -> DiagnosticsSnapshot {
        DiagnosticsSnapshot {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            device_id: device_id.to_string(),
            fingerprint_short: fingerprint_short.to_string(),
            listen_addr: listen_addr.to_string(),
            uptime_secs: self.started_at.elapsed().as_secs(),
            interfaces: self.net_adapter.snapshot(),
            recent_connections: self
                .recent_connections
                .read()
                .expect("diagnostics lock poisoned")
                .iter()
                .cloned()
                .collect(),
            discovery_notices: self
                .discovery_notices
                .read()
                .expect("diagnostics lock poisoned")
                .iter()
                .cloned()
                .collect(),
            pending_recovery_count,
            active_transfer_count,
        }
    }
}
