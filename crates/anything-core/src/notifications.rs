use std::collections::VecDeque;
use std::sync::{Arc, RwLock};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    IncomingTransfer,
    TransferCompleted,
    TransferFailed,
    DevicePaired,
    ClipboardReceived,
    Warning,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppNotification {
    pub id: Uuid,
    pub kind: NotificationKind,
    pub title: String,
    pub body: String,
    pub timestamp_unix_ms: i64,
    pub read: bool,
}

#[derive(Clone)]
pub struct NotificationManager {
    items: Arc<RwLock<VecDeque<AppNotification>>>,
    tx: broadcast::Sender<AppNotification>,
}

impl Default for NotificationManager {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationManager {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(64);
        Self {
            items: Arc::new(RwLock::new(VecDeque::new())),
            tx,
        }
    }

    pub fn push(
        &self,
        kind: NotificationKind,
        title: impl Into<String>,
        body: impl Into<String>,
    ) -> AppNotification {
        let n = AppNotification {
            id: Uuid::new_v4(),
            kind,
            title: title.into(),
            body: body.into(),
            timestamp_unix_ms: Utc::now().timestamp_millis(),
            read: false,
        };
        {
            let mut guard = self.items.write().expect("notifications lock poisoned");
            guard.push_front(n.clone());
            while guard.len() > 100 {
                guard.pop_back();
            }
        }
        let _ = self.tx.send(n.clone());
        n
    }

    pub fn list(&self) -> Vec<AppNotification> {
        self.items
            .read()
            .expect("notifications lock poisoned")
            .iter()
            .cloned()
            .collect()
    }

    pub fn mark_all_read(&self) {
        let mut guard = self.items.write().expect("notifications lock poisoned");
        for item in guard.iter_mut() {
            item.read = true;
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AppNotification> {
        self.tx.subscribe()
    }
}
