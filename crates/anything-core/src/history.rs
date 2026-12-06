use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use anything_transfer::TransferRole;

use crate::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryStatus {
    Completed,
    Failed,
    Canceled,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferHistoryEntry {
    pub transfer_id: Uuid,
    pub role: TransferRole,
    pub peer_device_id: String,
    pub peer_name: String,
    pub items: Vec<String>,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub resumed_bytes: u64,
    pub average_speed_bytes_per_sec: f64,
    pub status: HistoryStatus,
    pub saved_paths: Vec<PathBuf>,
    pub error: Option<String>,
    pub timestamp_unix_ms: i64,
}

#[derive(Serialize, Deserialize, Default)]
struct PersistedHistory {
    version: u16,
    entries: Vec<TransferHistoryEntry>,
}

/// Persistent transfer audit log recording sent and received transfers cleanly.
#[derive(Clone)]
pub struct TransferHistory {
    path: Option<PathBuf>,
    entries: Arc<RwLock<Vec<TransferHistoryEntry>>>,
}

impl Default for TransferHistory {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl TransferHistory {
    pub fn in_memory() -> Self {
        Self {
            path: None,
            entries: Arc::new(RwLock::new(Vec::new())),
        }
    }

    pub fn load_or_create(path: &Path) -> Result<Self, CoreError> {
        let mut entries = Vec::new();
        if path.exists() {
            let raw = fs::read_to_string(path)?;
            if !raw.trim().is_empty() {
                if let Ok(parsed) = serde_json::from_str::<PersistedHistory>(&raw) {
                    entries = parsed.entries;
                }
            }
        }
        let history = Self {
            path: Some(path.to_path_buf()),
            entries: Arc::new(RwLock::new(entries)),
        };
        if !path.exists() {
            history.persist()?;
        }
        Ok(history)
    }

    pub fn record(&self, mut entry: TransferHistoryEntry) -> Result<(), CoreError> {
        if entry.timestamp_unix_ms == 0 {
            entry.timestamp_unix_ms = Utc::now().timestamp_millis();
        }
        {
            let mut guard = self.entries.write().expect("history lock poisoned");
            guard.insert(0, entry);
            if guard.len() > 500 {
                guard.truncate(500);
            }
        }
        self.persist()
    }

    pub fn list(&self) -> Vec<TransferHistoryEntry> {
        self.entries
            .read()
            .expect("history lock poisoned")
            .clone()
    }

    pub fn clear(&self) -> Result<(), CoreError> {
        self.entries.write().expect("history lock poisoned").clear();
        self.persist()
    }

    fn persist(&self) -> Result<(), CoreError> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let entries = self.entries.read().expect("history lock poisoned").clone();
        let payload = PersistedHistory {
            version: 1,
            entries,
        };
        let json = serde_json::to_string_pretty(&payload)
            .map_err(|e| CoreError::InvalidConfig(e.to_string()))?;
        let tmp = path.with_extension("history.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}
