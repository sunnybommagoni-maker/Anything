use std::fs;
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use anything_protocol::ResumeItemState;

use crate::TransferError;

/// Compact LSB-first verified chunk bitset supporting compact wire exchange and persistence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedChunkBitset {
    pub chunk_count: u64,
    pub bytes: Vec<u8>,
}

impl VerifiedChunkBitset {
    pub fn new(chunk_count: u64) -> Self {
        let byte_len = chunk_count.div_ceil(8) as usize;
        Self {
            chunk_count,
            bytes: vec![0u8; byte_len],
        }
    }

    pub fn from_base64(chunk_count: u64, b64: &str) -> Result<Self, TransferError> {
        let mut raw = STANDARD
            .decode(b64.trim())
            .map_err(|e| TransferError::ProtocolState(format!("invalid resume bitset: {e}")))?;
        let expected_len = chunk_count.div_ceil(8) as usize;
        raw.resize(expected_len, 0);
        Ok(Self {
            chunk_count,
            bytes: raw,
        })
    }

    pub fn to_base64(&self) -> String {
        STANDARD.encode(&self.bytes)
    }

    pub fn mark_verified(&mut self, index: u64) {
        if index >= self.chunk_count {
            return;
        }
        let byte_idx = (index / 8) as usize;
        let bit_idx = (index % 8) as u8;
        if let Some(slot) = self.bytes.get_mut(byte_idx) {
            *slot |= 1u8 << bit_idx;
        }
    }

    pub fn is_verified(&self, index: u64) -> bool {
        if index >= self.chunk_count {
            return false;
        }
        let byte_idx = (index / 8) as usize;
        let bit_idx = (index % 8) as u8;
        self.bytes
            .get(byte_idx)
            .map(|b| (b & (1u8 << bit_idx)) != 0)
            .unwrap_or(false)
    }

    pub fn verified_count(&self) -> u64 {
        let mut total = 0u64;
        for idx in 0..self.chunk_count {
            if self.is_verified(idx) {
                total += 1;
            }
        }
        total
    }

    pub fn is_complete(&self) -> bool {
        self.verified_count() == self.chunk_count
    }

    pub fn verified_bytes(&self, total_size: u64, chunk_size: u32) -> u64 {
        if self.chunk_count == 0 {
            return 0;
        }
        let cs = chunk_size as u64;
        let mut sum = 0u64;
        for idx in 0..self.chunk_count {
            if self.is_verified(idx) {
                let start = idx * cs;
                let end = (start + cs).min(total_size);
                sum += end.saturating_sub(start);
            }
        }
        sum
    }

    pub fn to_resume_state(&self, item_index: u32, total_size: u64, chunk_size: u32) -> ResumeItemState {
        ResumeItemState {
            item_index,
            verified_chunks_bitset_b64: self.to_base64(),
            verified_bytes: self.verified_bytes(total_size, chunk_size),
            completed: self.is_complete(),
        }
    }
}

/// Atomic recovery checkpoint persisted on the receiver for a single file item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferCheckpoint {
    pub transfer_id: Uuid,
    pub item_index: u32,
    pub relative_path: String,
    pub part_file_path: PathBuf,
    pub final_destination_path: PathBuf,
    pub size_bytes: u64,
    pub chunk_size: u32,
    pub chunk_count: u64,
    pub expected_blake3_hex: String,
    pub bitset: VerifiedChunkBitset,
    pub updated_unix_ms: i64,
}

/// Crash-safe persistent store of `.anything.part` staging files and verified chunk bitsets.
#[derive(Debug, Clone)]
pub struct TransferRecoveryStore {
    staging_dir: PathBuf,
}

impl TransferRecoveryStore {
    pub fn new(staging_dir: impl Into<PathBuf>) -> Result<Self, TransferError> {
        let dir = staging_dir.into();
        fs::create_dir_all(&dir)?;
        Ok(Self { staging_dir: dir })
    }

    pub fn staging_dir(&self) -> &Path {
        &self.staging_dir
    }

    pub fn checkpoint_path(&self, transfer_id: Uuid, item_index: u32) -> PathBuf {
        self.staging_dir
            .join(format!("{transfer_id}.{item_index}.ckpt.json"))
    }

    pub fn part_file_path(&self, transfer_id: Uuid, item_index: u32) -> PathBuf {
        self.staging_dir
            .join(format!("{transfer_id}.{item_index}.anything.part"))
    }

    pub fn load_matching(
        &self,
        transfer_id: Uuid,
        item_index: u32,
        expected_blake3_hex: &str,
        size_bytes: u64,
        chunk_size: u32,
    ) -> Option<TransferCheckpoint> {
        let path = self.checkpoint_path(transfer_id, item_index);
        let raw = fs::read_to_string(&path).ok()?;
        let ckpt: TransferCheckpoint = serde_json::from_str(&raw).ok()?;
        if ckpt.expected_blake3_hex == expected_blake3_hex
            && ckpt.size_bytes == size_bytes
            && ckpt.chunk_size == chunk_size
            && ckpt.part_file_path.exists()
        {
            Some(ckpt)
        } else {
            None
        }
    }

    pub fn save(&self, ckpt: &mut TransferCheckpoint) -> Result<(), TransferError> {
        ckpt.updated_unix_ms = Utc::now().timestamp_millis();
        let path = self.checkpoint_path(ckpt.transfer_id, ckpt.item_index);
        let tmp = path.with_extension("ckpt.tmp");
        let json = serde_json::to_string_pretty(ckpt)?;
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn remove_checkpoint(&self, transfer_id: Uuid, item_index: u32) {
        let _ = fs::remove_file(self.checkpoint_path(transfer_id, item_index));
    }

    pub fn remove_all_for_transfer(&self, transfer_id: Uuid) {
        let prefix = format!("{transfer_id}.");
        if let Ok(entries) = fs::read_dir(&self.staging_dir) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    if name.starts_with(&prefix) {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
        }
    }

    pub fn list_pending_checkpoints(&self) -> Vec<TransferCheckpoint> {
        let mut out = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.staging_dir) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    if name.ends_with(".ckpt.json") {
                        if let Ok(raw) = fs::read_to_string(entry.path()) {
                            if let Ok(ckpt) = serde_json::from_str::<TransferCheckpoint>(&raw) {
                                out.push(ckpt);
                            }
                        }
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitset_and_checkpoint_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let store = TransferRecoveryStore::new(dir.path()).unwrap();
        let tid = Uuid::new_v4();
        let part = store.part_file_path(tid, 0);
        fs::write(&part, b"partial").unwrap();

        let mut bs = VerifiedChunkBitset::new(10);
        bs.mark_verified(0);
        bs.mark_verified(7);
        bs.mark_verified(9);
        assert_eq!(bs.verified_count(), 3);
        assert!(!bs.is_complete());

        let mut ckpt = TransferCheckpoint {
            transfer_id: tid,
            item_index: 0,
            relative_path: "video.mp4".into(),
            part_file_path: part,
            final_destination_path: dir.path().join("video.mp4"),
            size_bytes: 5_000_000,
            chunk_size: 512 * 1024,
            chunk_count: 10,
            expected_blake3_hex: "abc123".into(),
            bitset: bs.clone(),
            updated_unix_ms: 0,
        };
        store.save(&mut ckpt).unwrap();

        let loaded = store
            .load_matching(tid, 0, "abc123", 5_000_000, 512 * 1024)
            .expect("checkpoint should load");
        assert!(loaded.bitset.is_verified(0));
        assert!(!loaded.bitset.is_verified(1));
        assert!(loaded.bitset.is_verified(9));
    }
}
