use std::collections::VecDeque;
use std::sync::{Arc, RwLock};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardDirection {
    Sent,
    Received,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub clip_id: Uuid,
    pub direction: ClipboardDirection,
    pub content_type: String,
    pub text: String,
    pub peer_device_id: String,
    pub peer_name: String,
    pub timestamp_unix_ms: i64,
}

/// Manages permission-checked clipboard sharing history and payload size caps.
#[derive(Clone, Default)]
pub struct ClipboardSharing {
    entries: Arc<RwLock<VecDeque<ClipboardEntry>>>,
}

const MAX_CLIPBOARD_BYTES: usize = 256 * 1024;
const MAX_CLIPBOARD_HISTORY: usize = 50;

impl ClipboardSharing {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate_text(text: &str) -> Result<(), String> {
        if text.is_empty() {
            return Err("clipboard text cannot be empty".into());
        }
        if text.len() > MAX_CLIPBOARD_BYTES {
            return Err(format!(
                "clipboard text exceeds {MAX_CLIPBOARD_BYTES} byte cap"
            ));
        }
        Ok(())
    }

    pub fn record(
        &self,
        clip_id: Uuid,
        direction: ClipboardDirection,
        content_type: impl Into<String>,
        text: impl Into<String>,
        peer_device_id: impl Into<String>,
        peer_name: impl Into<String>,
    ) -> ClipboardEntry {
        let entry = ClipboardEntry {
            clip_id,
            direction,
            content_type: content_type.into(),
            text: text.into(),
            peer_device_id: peer_device_id.into(),
            peer_name: peer_name.into(),
            timestamp_unix_ms: Utc::now().timestamp_millis(),
        };
        let mut guard = self.entries.write().expect("clipboard lock poisoned");
        guard.push_front(entry.clone());
        while guard.len() > MAX_CLIPBOARD_HISTORY {
            guard.pop_back();
        }
        entry
    }

    pub fn list(&self) -> Vec<ClipboardEntry> {
        self.entries
            .read()
            .expect("clipboard lock poisoned")
            .iter()
            .cloned()
            .collect()
    }
}
