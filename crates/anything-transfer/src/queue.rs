use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::sync::{watch, Semaphore};
use uuid::Uuid;

use crate::engine::{TransferControlSignal, TransferProgress, TransferRole};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransferPriority {
    High = 0,
    #[default]
    Normal = 1,
    Low = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    Queued,
    AwaitingAcceptance,
    Active,
    Paused,
    Completed,
    Failed,
    Canceled,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueuedTransfer {
    pub transfer_id: Uuid,
    pub role: TransferRole,
    pub peer_device_id: String,
    pub peer_name: String,
    pub priority: TransferPriority,
    pub state: TransferState,
    pub item_names: Vec<String>,
    pub file_count: usize,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub speed_bytes_per_sec: f64,
    pub eta_seconds: Option<u64>,
    pub resumed_from_bytes: u64,
    pub error: Option<String>,
    pub created_unix_ms: i64,
    pub updated_unix_ms: i64,
}

/// Manages active and queued transfers with priority concurrency slots and pause/resume/cancel handles.
#[derive(Clone)]
pub struct TransferQueue {
    semaphore: Arc<Semaphore>,
    inner: Arc<RwLock<QueueInner>>,
}

struct QueueInner {
    entries: HashMap<Uuid, QueuedTransfer>,
    signals: HashMap<Uuid, watch::Sender<TransferControlSignal>>,
}

impl TransferQueue {
    pub fn new(max_concurrent_transfers: usize) -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(max_concurrent_transfers.max(1))),
            inner: Arc::new(RwLock::new(QueueInner {
                entries: HashMap::new(),
                signals: HashMap::new(),
            })),
        }
    }

    pub fn concurrency_semaphore(&self) -> Arc<Semaphore> {
        Arc::clone(&self.semaphore)
    }

    pub fn enqueue(
        &self,
        transfer_id: Uuid,
        role: TransferRole,
        peer_device_id: String,
        peer_name: String,
        priority: TransferPriority,
        item_names: Vec<String>,
        total_bytes: u64,
    ) -> watch::Receiver<TransferControlSignal> {
        let now = Utc::now().timestamp_millis();
        let file_count = item_names.len();
        let entry = QueuedTransfer {
            transfer_id,
            role,
            peer_device_id,
            peer_name,
            priority,
            state: TransferState::Queued,
            item_names,
            file_count,
            total_bytes,
            transferred_bytes: 0,
            speed_bytes_per_sec: 0.0,
            eta_seconds: None,
            resumed_from_bytes: 0,
            error: None,
            created_unix_ms: now,
            updated_unix_ms: now,
        };
        let (tx, rx) = watch::channel(TransferControlSignal::Run);
        let mut guard = self.inner.write().expect("queue lock poisoned");
        guard.entries.insert(transfer_id, entry);
        guard.signals.insert(transfer_id, tx);
        rx
    }

    pub fn update_state(&self, transfer_id: Uuid, state: TransferState, error: Option<String>) {
        let mut guard = self.inner.write().expect("queue lock poisoned");
        if let Some(entry) = guard.entries.get_mut(&transfer_id) {
            entry.state = state;
            entry.error = error;
            entry.updated_unix_ms = Utc::now().timestamp_millis();
        }
    }

    pub fn update_progress(&self, progress: &TransferProgress) {
        let mut guard = self.inner.write().expect("queue lock poisoned");
        if let Some(entry) = guard.entries.get_mut(&progress.transfer_id) {
            entry.transferred_bytes = progress.bytes_transferred;
            entry.total_bytes = progress.total_bytes;
            entry.speed_bytes_per_sec = progress.speed_bytes_per_sec;
            entry.eta_seconds = progress.eta_seconds;
            if progress.resumed_from_bytes > entry.resumed_from_bytes {
                entry.resumed_from_bytes = progress.resumed_from_bytes;
            }
            entry.state = TransferState::Active;
            entry.updated_unix_ms = Utc::now().timestamp_millis();
        }
    }

    pub fn pause(&self, transfer_id: Uuid) -> bool {
        let mut guard = self.inner.write().expect("queue lock poisoned");
        if let Some(tx) = guard.signals.get(&transfer_id) {
            let _ = tx.send(TransferControlSignal::Pause);
        }
        if let Some(entry) = guard.entries.get_mut(&transfer_id) {
            if matches!(entry.state, TransferState::Active | TransferState::Queued | TransferState::AwaitingAcceptance) {
                entry.state = TransferState::Paused;
                entry.updated_unix_ms = Utc::now().timestamp_millis();
                return true;
            }
        }
        false
    }

    pub fn resume_signal(&self, transfer_id: Uuid) -> Option<watch::Receiver<TransferControlSignal>> {
        let mut guard = self.inner.write().expect("queue lock poisoned");
        let (tx, rx) = watch::channel(TransferControlSignal::Run);
        guard.signals.insert(transfer_id, tx);
        if let Some(entry) = guard.entries.get_mut(&transfer_id) {
            entry.state = TransferState::Queued;
            entry.error = None;
            entry.updated_unix_ms = Utc::now().timestamp_millis();
            return Some(rx);
        }
        None
    }

    pub fn cancel(&self, transfer_id: Uuid, reason: &str) -> bool {
        let mut guard = self.inner.write().expect("queue lock poisoned");
        if let Some(tx) = guard.signals.get(&transfer_id) {
            let _ = tx.send(TransferControlSignal::Cancel(reason.to_string()));
        }
        if let Some(entry) = guard.entries.get_mut(&transfer_id) {
            entry.state = TransferState::Canceled;
            entry.error = Some(reason.to_string());
            entry.updated_unix_ms = Utc::now().timestamp_millis();
            return true;
        }
        false
    }

    pub fn get(&self, transfer_id: Uuid) -> Option<QueuedTransfer> {
        self.inner
            .read()
            .expect("queue lock poisoned")
            .entries
            .get(&transfer_id)
            .cloned()
    }

    pub fn list(&self) -> Vec<QueuedTransfer> {
        let mut items: Vec<_> = self
            .inner
            .read()
            .expect("queue lock poisoned")
            .entries
            .values()
            .cloned()
            .collect();
        items.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then_with(|| b.created_unix_ms.cmp(&a.created_unix_ms))
        });
        items
    }
}
