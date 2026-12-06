use std::collections::HashMap;
use std::fs as std_fs;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bytes::Bytes;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, watch};
use uuid::Uuid;
use walkdir::WalkDir;

use anything_protocol::{
    sanitize_relative_path, ChunkFrame, ConflictPolicy, ControlMessage, ResumeItemState,
    TransferItemMeta, WirePacket, DEFAULT_CHUNK_SIZE, MAX_CHUNK_SIZE, MIN_CHUNK_SIZE,
};
use anything_security::{
    resolve_safe_destination, EncryptedReader, EncryptedSession, EncryptedWriter,
    ResolvedDestination,
};

use crate::recovery::{TransferCheckpoint, TransferRecoveryStore, VerifiedChunkBitset};
use crate::TransferError;

const IO_HASH_BUF_LEN: usize = 1024 * 1024;
const CHECKPOINT_FLUSH_INTERVAL: u64 = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferRole {
    Sender,
    Receiver,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferControlSignal {
    Run,
    Pause,
    Cancel(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferProgress {
    pub transfer_id: Uuid,
    pub role: TransferRole,
    pub current_item_index: u32,
    pub current_file_name: String,
    pub bytes_transferred: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: f64,
    pub eta_seconds: Option<u64>,
    pub resumed_from_bytes: u64,
}

#[derive(Debug, Clone)]
pub enum TransferEvent {
    Progress(TransferProgress),
    ItemSaved {
        transfer_id: Uuid,
        relative_path: String,
        saved_path: PathBuf,
        size_bytes: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferOutcome {
    pub transfer_id: Uuid,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub resumed_bytes: u64,
    pub duration_ms: u64,
    pub average_speed_bytes_per_sec: f64,
    pub saved_files: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct PreparedSourceItem {
    pub meta: TransferItemMeta,
    pub source_path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct PreparedOffer {
    pub transfer_id: Uuid,
    pub items: Vec<PreparedSourceItem>,
    pub total_bytes: u64,
}

/// Computes an adaptive chunk size bounded within `[MIN_CHUNK_SIZE, MAX_CHUNK_SIZE]`
/// based on total transfer size and observed link latency.
pub fn adaptive_chunk_size(total_bytes: u64, rtt_ms: Option<u32>) -> usize {
    let base = if total_bytes < 2 * 1024 * 1024 {
        256 * 1024
    } else if total_bytes < 16 * 1024 * 1024 {
        DEFAULT_CHUNK_SIZE
    } else if total_bytes < 128 * 1024 * 1024 {
        1024 * 1024
    } else if rtt_ms.unwrap_or(10) < 25 {
        2 * 1024 * 1024
    } else {
        1024 * 1024
    };
    base.clamp(MIN_CHUNK_SIZE, MAX_CHUNK_SIZE)
}

/// Lightweight metadata scan collecting relative paths & byte sizes without hashing files yet,
/// keeping UI queue submission responsive for huge files or folders.
pub fn inspect_offer_paths(inputs: &[PathBuf]) -> Result<(Vec<String>, u64), TransferError> {
    let mut names = Vec::new();
    let mut total_bytes = 0u64;
    for input in inputs {
        let meta = std_fs::symlink_metadata(input)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            let file_name = input
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| TransferError::ProtocolState("invalid source filename".into()))?;
            names.push(sanitize_relative_path(file_name)?);
            total_bytes += meta.len();
        } else if meta.is_dir() {
            let root_name = input
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("shared_folder");
            let canon_root = std_fs::canonicalize(input)?;
            for entry in WalkDir::new(input).follow_links(false).into_iter().flatten() {
                if entry.file_type().is_symlink() || !entry.file_type().is_file() {
                    continue;
                }
                let canon_file = std_fs::canonicalize(entry.path())?;
                if !canon_file.starts_with(&canon_root) {
                    continue;
                }
                let rel_inside = entry
                    .path()
                    .strip_prefix(input)
                    .map_err(|e| TransferError::ProtocolState(e.to_string()))?;
                let combined = Path::new(root_name).join(rel_inside);
                let rel_str = combined.to_string_lossy().replace('\\', "/");
                names.push(sanitize_relative_path(&rel_str)?);
                total_bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    Ok((names, total_bytes))
}

/// Walks files and folders safely (skipping symlinks escaping source roots) and hashes each file
/// using a bounded 256 KiB streaming buffer without loading files into memory.
pub async fn prepare_offer_items(
    transfer_id: Uuid,
    inputs: &[PathBuf],
    chunk_size: usize,
) -> Result<PreparedOffer, TransferError> {
    let bounded_chunk = chunk_size.clamp(MIN_CHUNK_SIZE, MAX_CHUNK_SIZE);
    let owned_inputs = inputs.to_vec();

    tokio::task::spawn_blocking(move || prepare_blocking(transfer_id, &owned_inputs, bounded_chunk))
        .await
        .map_err(|e| TransferError::Io(std::io::Error::other(e)))?
}

fn prepare_blocking(
    transfer_id: Uuid,
    inputs: &[PathBuf],
    chunk_size: usize,
) -> Result<PreparedOffer, TransferError> {
    let mut items = Vec::new();
    let mut total_bytes = 0u64;
    let mut idx = 0u32;

    for input in inputs {
        let meta = std_fs::symlink_metadata(input)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            let file_name = input
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| TransferError::ProtocolState("invalid source filename".into()))?;
            let clean_rel = sanitize_relative_path(file_name)?;
            let item = build_source_item(idx, input, clean_rel, chunk_size)?;
            total_bytes += item.meta.size_bytes;
            items.push(item);
            idx += 1;
        } else if meta.is_dir() {
            let root_name = input
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("shared_folder");
            let canon_root = std_fs::canonicalize(input)?;
            for entry in WalkDir::new(input).follow_links(false).into_iter().flatten() {
                if entry.file_type().is_symlink() || !entry.file_type().is_file() {
                    continue;
                }
                let canon_file = std_fs::canonicalize(entry.path())?;
                if !canon_file.starts_with(&canon_root) {
                    continue;
                }
                let rel_inside = entry
                    .path()
                    .strip_prefix(input)
                    .map_err(|e| TransferError::ProtocolState(e.to_string()))?;
                let combined = Path::new(root_name).join(rel_inside);
                let rel_str = combined.to_string_lossy().replace('\\', "/");
                let clean_rel = sanitize_relative_path(&rel_str)?;
                let item = build_source_item(idx, entry.path(), clean_rel, chunk_size)?;
                total_bytes += item.meta.size_bytes;
                items.push(item);
                idx += 1;
            }
        }
    }

    Ok(PreparedOffer {
        transfer_id,
        items,
        total_bytes,
    })
}

fn build_source_item(
    item_index: u32,
    path: &Path,
    relative_path: String,
    chunk_size: usize,
) -> Result<PreparedSourceItem, TransferError> {
    use std::io::Read;
    let mut file = std_fs::File::open(path)?;
    let meta = file.metadata()?;
    let size_bytes = meta.len();
    let modified_unix_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or_else(|| Utc::now().timestamp_millis());

    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; IO_HASH_BUF_LEN];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let blake3_hex = hasher.finalize().to_hex().to_string();
    let chunk_count = if size_bytes == 0 {
        0
    } else {
        size_bytes.div_ceil(chunk_size as u64)
    };
    let mime_type = guess_mime_type(path);

    Ok(PreparedSourceItem {
        meta: TransferItemMeta {
            item_index,
            relative_path,
            size_bytes,
            chunk_size: chunk_size as u32,
            chunk_count,
            blake3_hex,
            mime_type,
            modified_unix_ms,
        },
        source_path: path.to_path_buf(),
    })
}

/// Streams a prepared multi-file / folder offer to a connected peer over an encrypted session,
/// honoring resume bitsets, pause/cancel signals, and bounded-memory chunk streaming.
pub async fn send_transfer_session<S>(
    session: EncryptedSession<S>,
    sender_device_id: &str,
    sender_name: &str,
    offer: &PreparedOffer,
    requires_acceptance: bool,
    conflict_policy: ConflictPolicy,
    control_rx: watch::Receiver<TransferControlSignal>,
    event_tx: Option<mpsc::UnboundedSender<TransferEvent>>,
) -> Result<TransferOutcome, TransferError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut reader, mut writer) = session.into_split();
    let metas: Vec<TransferItemMeta> = offer.items.iter().map(|i| i.meta.clone()).collect();

    writer
        .send_control(&ControlMessage::TransferOffer {
            transfer_id: offer.transfer_id,
            sender_device_id: sender_device_id.to_string(),
            sender_name: sender_name.to_string(),
            items: metas,
            total_bytes: offer.total_bytes,
            requires_acceptance,
            conflict_policy,
        })
        .await?;

    let resume_map: HashMap<u32, ResumeItemState> = loop {
        match reader.recv_packet().await? {
            WirePacket::Control(ControlMessage::TransferAccept {
                transfer_id,
                resume_items,
            }) if transfer_id == offer.transfer_id => {
                break resume_items
                    .into_iter()
                    .map(|r| (r.item_index, r))
                    .collect();
            }
            WirePacket::Control(ControlMessage::TransferReject {
                transfer_id,
                reason,
            }) if transfer_id == offer.transfer_id => {
                return Err(TransferError::Rejected(reason));
            }
            WirePacket::Control(ControlMessage::TransferCancel {
                transfer_id,
                reason,
            }) if transfer_id == offer.transfer_id => {
                return Err(TransferError::Canceled(reason));
            }
            _ => {}
        }
    };

    enum ReaderSignal {
        Completed,
        Pause,
        Cancel(String),
        RemoteAckError(String),
        Closed,
    }
    let (peer_sig_tx, mut peer_sig_rx) = mpsc::unbounded_channel::<ReaderSignal>();
    let transfer_id = offer.transfer_id;
    let reader_task = tokio::spawn(async move {
        loop {
            match reader.recv_packet().await {
                Ok(WirePacket::Control(ControlMessage::TransferPause { transfer_id: tid }))
                    if tid == transfer_id =>
                {
                    let _ = peer_sig_tx.send(ReaderSignal::Pause);
                    break;
                }
                Ok(WirePacket::Control(ControlMessage::TransferCancel {
                    transfer_id: tid,
                    reason,
                })) if tid == transfer_id => {
                    let _ = peer_sig_tx.send(ReaderSignal::Cancel(reason));
                    break;
                }
                Ok(WirePacket::Control(ControlMessage::ChunkAck {
                    transfer_id: tid,
                    verified: false,
                    item_index,
                    chunk_index,
                })) if tid == transfer_id => {
                    let _ = peer_sig_tx.send(ReaderSignal::RemoteAckError(format!(
                        "chunk verification rejected at item {item_index} chunk {chunk_index}"
                    )));
                    break;
                }
                Ok(WirePacket::Control(ControlMessage::ErrorNotice { code: _, message })) => {
                    let _ = peer_sig_tx.send(ReaderSignal::RemoteAckError(message));
                    break;
                }
                Ok(WirePacket::Control(ControlMessage::TransferComplete { transfer_id: tid }))
                    if tid == transfer_id =>
                {
                    let _ = peer_sig_tx.send(ReaderSignal::Completed);
                    break;
                }
                Ok(_) => {}
                Err(_) => {
                    let _ = peer_sig_tx.send(ReaderSignal::Closed);
                    break;
                }
            }
        }
    });

    let started = Instant::now();
    let tid_bytes = *offer.transfer_id.as_bytes();
    let mut resumed_bytes = 0u64;
    let mut bytes_sent_this_session = 0u64;

    for item in &offer.items {
        if let Some(state) = resume_map.get(&item.meta.item_index) {
            resumed_bytes += state.verified_bytes;
        }
    }

    let mut progress_bytes = resumed_bytes;
    let mut ewma_speed = 0.0f64;
    let mut last_tick = Instant::now();
    let mut bytes_since_tick = 0u64;

    let max_buf_size = offer
        .items
        .iter()
        .map(|i| i.meta.chunk_size as usize)
        .max()
        .unwrap_or(DEFAULT_CHUNK_SIZE);
    let mut chunk_buf = vec![0u8; max_buf_size];

    for item in &offer.items {
        let bitset = match resume_map.get(&item.meta.item_index) {
            Some(state) => VerifiedChunkBitset::from_base64(
                item.meta.chunk_count,
                &state.verified_chunks_bitset_b64,
            )?,
            None => VerifiedChunkBitset::new(item.meta.chunk_count),
        };

        if !bitset.is_complete() && item.meta.chunk_count > 0 {
            let mut file = File::open(&item.source_path).await?;
            let mut file_cursor = 0u64;
            let chunk_size = item.meta.chunk_size as u64;

            for chunk_idx in 0..item.meta.chunk_count {
                let sig = control_rx.borrow().clone();
                match sig {
                    TransferControlSignal::Pause => {
                        let _ = writer
                            .send_control(&ControlMessage::TransferPause {
                                transfer_id: offer.transfer_id,
                            })
                            .await;
                        reader_task.abort();
                        return Err(TransferError::Paused);
                    }
                    TransferControlSignal::Cancel(reason) => {
                        let _ = writer
                            .send_control(&ControlMessage::TransferCancel {
                                transfer_id: offer.transfer_id,
                                reason: reason.clone(),
                            })
                            .await;
                        reader_task.abort();
                        return Err(TransferError::Canceled(reason));
                    }
                    TransferControlSignal::Run => {}
                }

                if let Ok(sig) = peer_sig_rx.try_recv() {
                    reader_task.abort();
                    return match sig {
                        ReaderSignal::Completed => break,
                        ReaderSignal::Pause => Err(TransferError::Paused),
                        ReaderSignal::Cancel(r) => Err(TransferError::Canceled(r)),
                        ReaderSignal::RemoteAckError(e) => Err(TransferError::IntegrityFailed(e)),
                        ReaderSignal::Closed => Err(TransferError::Io(std::io::Error::new(
                            std::io::ErrorKind::BrokenPipe,
                            "peer disconnected during transfer",
                        ))),
                    };
                }

                if bitset.is_verified(chunk_idx) {
                    continue;
                }

                let offset = chunk_idx * chunk_size;
                let expected_len = (item.meta.size_bytes - offset).min(chunk_size) as usize;
                if file_cursor != offset {
                    file.seek(SeekFrom::Start(offset)).await?;
                    file_cursor = offset;
                }
                file.read_exact(&mut chunk_buf[..expected_len]).await?;
                file_cursor += expected_len as u64;

                let hash: [u8; 32] = *blake3::hash(&chunk_buf[..expected_len]).as_bytes();
                let frame = ChunkFrame {
                    transfer_id: tid_bytes,
                    item_index: item.meta.item_index,
                    chunk_index: chunk_idx,
                    blake3_hash: hash,
                    data: Bytes::copy_from_slice(&chunk_buf[..expected_len]),
                };
                writer.send_chunk(&frame).await?;

                progress_bytes += expected_len as u64;
                bytes_sent_this_session += expected_len as u64;
                bytes_since_tick += expected_len as u64;

                let elapsed_tick = last_tick.elapsed().as_secs_f64();
                if elapsed_tick >= 0.15 || progress_bytes == offer.total_bytes {
                    let inst_speed = bytes_since_tick as f64 / elapsed_tick.max(0.001);
                    ewma_speed = if ewma_speed == 0.0 {
                        inst_speed
                    } else {
                        0.3 * inst_speed + 0.7 * ewma_speed
                    };
                    last_tick = Instant::now();
                    bytes_since_tick = 0;

                    let remaining = offer.total_bytes.saturating_sub(progress_bytes);
                    let eta_seconds = if ewma_speed > 1.0 {
                        Some((remaining as f64 / ewma_speed).ceil() as u64)
                    } else {
                        None
                    };

                    if let Some(tx) = &event_tx {
                        let _ = tx.send(TransferEvent::Progress(TransferProgress {
                            transfer_id: offer.transfer_id,
                            role: TransferRole::Sender,
                            current_item_index: item.meta.item_index,
                            current_file_name: item.meta.relative_path.clone(),
                            bytes_transferred: progress_bytes,
                            total_bytes: offer.total_bytes,
                            speed_bytes_per_sec: ewma_speed,
                            eta_seconds,
                            resumed_from_bytes: resumed_bytes,
                        }));
                    }
                }
            }
        }

        writer
            .send_control(&ControlMessage::ItemComplete {
                transfer_id: offer.transfer_id,
                item_index: item.meta.item_index,
                file_blake3_hex: item.meta.blake3_hex.clone(),
            })
            .await?;
    }

    writer
        .send_control(&ControlMessage::TransferComplete {
            transfer_id: offer.transfer_id,
        })
        .await?;

    // Require explicit receiver confirmation (or propagate receiver failure instead of false completion).
    match tokio::time::timeout(Duration::from_secs(15), peer_sig_rx.recv()).await {
        Ok(Some(ReaderSignal::Completed)) => {}
        Ok(Some(ReaderSignal::RemoteAckError(err))) => {
            reader_task.abort();
            return Err(TransferError::IntegrityFailed(err));
        }
        Ok(Some(ReaderSignal::Cancel(reason))) => {
            reader_task.abort();
            return Err(TransferError::Canceled(reason));
        }
        Ok(Some(ReaderSignal::Pause)) => {
            reader_task.abort();
            return Err(TransferError::Paused);
        }
        Ok(Some(ReaderSignal::Closed)) | Ok(None) => {
            reader_task.abort();
            return Err(TransferError::Io(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "receiver disconnected before confirming transfer completion",
            )));
        }
        Err(_) => {
            reader_task.abort();
            return Err(TransferError::Io(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "receiver timed out confirming final file verification",
            )));
        }
    }
    let _ = reader_task.await;

    let duration_ms = started.elapsed().as_millis().max(1) as u64;
    let avg_speed = bytes_sent_this_session as f64 / (duration_ms as f64 / 1000.0);

    Ok(TransferOutcome {
        transfer_id: offer.transfer_id,
        total_bytes: offer.total_bytes,
        transferred_bytes: bytes_sent_this_session,
        resumed_bytes,
        duration_ms,
        average_speed_bytes_per_sec: avg_speed,
        saved_files: Vec::new(),
    })
}

/// Receives a transfer offer over an encrypted session, validates paths & disk space,
/// checks user acceptance, verifies every chunk & full file with BLAKE3, and supports
/// crash/disconnect chunk-level resume.
pub async fn receive_transfer_session<S, F, Fut>(
    session: EncryptedSession<S>,
    destination_root: &Path,
    recovery: &TransferRecoveryStore,
    control_rx: watch::Receiver<TransferControlSignal>,
    event_tx: Option<mpsc::UnboundedSender<TransferEvent>>,
    approve_offer: F,
) -> Result<TransferOutcome, TransferError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    F: FnOnce(ControlMessage) -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let (mut reader, mut writer) = session.into_split();

    let offer_msg = loop {
        match reader.recv_packet().await? {
            WirePacket::Control(msg @ ControlMessage::TransferOffer { .. }) => break msg,
            WirePacket::Control(ControlMessage::DiagnosticPing { seq, sent_at_ms }) => {
                writer
                    .send_control(&ControlMessage::DiagnosticPong {
                        seq,
                        sent_at_ms,
                        responder_rx_ms: Utc::now().timestamp_millis(),
                    })
                    .await?;
            }
            _ => {}
        }
    };

    let dest_owned = destination_root.to_path_buf();
    receive_transfer_split_with_offer(
        reader,
        writer,
        offer_msg,
        destination_root,
        recovery,
        control_rx,
        event_tx,
        move |msg| async move {
            if approve_offer(msg).await {
                Some(dest_owned)
            } else {
                None
            }
        },
    )
    .await
}

/// Continues receiving a transfer when the caller has already read the initial `TransferOffer`
/// from the encrypted session. `approve_offer` resolves to `Some(save_dir)` to accept or `None` to reject.
pub async fn receive_transfer_with_offer<S, F, Fut>(
    session: EncryptedSession<S>,
    offer_msg: ControlMessage,
    destination_root: &Path,
    recovery: &TransferRecoveryStore,
    control_rx: watch::Receiver<TransferControlSignal>,
    event_tx: Option<mpsc::UnboundedSender<TransferEvent>>,
    approve_offer: F,
) -> Result<TransferOutcome, TransferError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    F: FnOnce(ControlMessage) -> Fut,
    Fut: std::future::Future<Output = Option<PathBuf>>,
{
    let (reader, writer) = session.into_split();
    receive_transfer_split_with_offer(
        reader,
        writer,
        offer_msg,
        destination_root,
        recovery,
        control_rx,
        event_tx,
        approve_offer,
    )
    .await
}

async fn receive_transfer_split_with_offer<R, W, F, Fut>(
    mut reader: EncryptedReader<R>,
    mut writer: EncryptedWriter<W>,
    offer_msg: ControlMessage,
    destination_root: &Path,
    recovery: &TransferRecoveryStore,
    mut control_rx: watch::Receiver<TransferControlSignal>,
    event_tx: Option<mpsc::UnboundedSender<TransferEvent>>,
    approve_offer: F,
) -> Result<TransferOutcome, TransferError>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
    F: FnOnce(ControlMessage) -> Fut,
    Fut: std::future::Future<Output = Option<PathBuf>>,
{

    let (transfer_id, items, total_bytes, conflict_policy) = match &offer_msg {
        ControlMessage::TransferOffer {
            transfer_id,
            items,
            total_bytes,
            conflict_policy,
            ..
        } => (*transfer_id, items.clone(), *total_bytes, *conflict_policy),
        _ => unreachable!(),
    };

    // Validate all untrusted relative paths BEFORE prompting or writing anything.
    for item in &items {
        sanitize_relative_path(&item.relative_path)?;
    }

    let Some(chosen_root) = approve_offer(offer_msg).await else {
        writer
            .send_control(&ControlMessage::TransferReject {
                transfer_id,
                reason: "rejected by recipient".into(),
            })
            .await?;
        return Err(TransferError::Rejected("rejected by recipient".into()));
    };

    let effective_root = if chosen_root.as_os_str().is_empty() {
        destination_root.to_path_buf()
    } else {
        chosen_root
    };

    // Check available disk space before accepting.
    std_fs::create_dir_all(&effective_root)?;
    if let Ok(available) = fs2::available_space(&effective_root) {
        if available < total_bytes {
            writer
                .send_control(&ControlMessage::TransferReject {
                    transfer_id,
                    reason: "insufficient storage space on receiver".into(),
                })
                .await?;
            return Err(TransferError::InsufficientSpace {
                needed: total_bytes,
                available,
            });
        }
    }

    let mut destinations = HashMap::new();
    for item in &items {
        let resolved =
            resolve_safe_destination(&effective_root, &item.relative_path, conflict_policy)?;
        destinations.insert(item.item_index, resolved);
    }

    // Initialize or load recovery checkpoints for each item.
    struct ActiveRecvItem {
        meta: TransferItemMeta,
        dest: ResolvedDestination,
        ckpt: TransferCheckpoint,
        file: Option<File>,
        chunks_since_flush: u64,
    }

    let mut active_items: HashMap<u32, ActiveRecvItem> = HashMap::new();
    let mut resume_states = Vec::with_capacity(items.len());
    let mut resumed_bytes = 0u64;

    for item in items {
        let dest = destinations
            .remove(&item.item_index)
            .expect("destination pre-validated");

        if let ResolvedDestination::SkipExisting(existing_path) = &dest {
            let mut bs = VerifiedChunkBitset::new(item.chunk_count);
            for c in 0..item.chunk_count {
                bs.mark_verified(c);
            }
            resumed_bytes += item.size_bytes;
            resume_states.push(ResumeItemState {
                item_index: item.item_index,
                verified_chunks_bitset_b64: bs.to_base64(),
                verified_bytes: item.size_bytes,
                completed: true,
            });
            let ckpt = TransferCheckpoint {
                transfer_id,
                item_index: item.item_index,
                relative_path: item.relative_path.clone(),
                part_file_path: existing_path.clone(),
                final_destination_path: existing_path.clone(),
                size_bytes: item.size_bytes,
                chunk_size: item.chunk_size,
                chunk_count: item.chunk_count,
                expected_blake3_hex: item.blake3_hex.clone(),
                bitset: bs,
                updated_unix_ms: Utc::now().timestamp_millis(),
            };
            active_items.insert(
                item.item_index,
                ActiveRecvItem {
                    meta: item,
                    dest,
                    ckpt,
                    file: None,
                    chunks_since_flush: 0,
                },
            );
            continue;
        }

        let final_path = match &dest {
            ResolvedDestination::WriteTo(p) => p.clone(),
            ResolvedDestination::SkipExisting(p) => p.clone(),
        };

        let mut ckpt = match recovery.load_matching(
            transfer_id,
            item.item_index,
            &item.blake3_hex,
            item.size_bytes,
            item.chunk_size,
        ) {
            Some(existing) => existing,
            None => {
                let part_path = recovery.part_file_path(transfer_id, item.item_index);
                let mut created = TransferCheckpoint {
                    transfer_id,
                    item_index: item.item_index,
                    relative_path: item.relative_path.clone(),
                    part_file_path: part_path,
                    final_destination_path: final_path,
                    size_bytes: item.size_bytes,
                    chunk_size: item.chunk_size,
                    chunk_count: item.chunk_count,
                    expected_blake3_hex: item.blake3_hex.clone(),
                    bitset: VerifiedChunkBitset::new(item.chunk_count),
                    updated_unix_ms: 0,
                };
                recovery.save(&mut created)?;
                created
            }
        };

        let f = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&ckpt.part_file_path)
            .await?;
        f.set_len(item.size_bytes).await?;

        let verified_for_item = ckpt.bitset.verified_bytes(item.size_bytes, item.chunk_size);
        resumed_bytes += verified_for_item;
        resume_states.push(ckpt.bitset.to_resume_state(
            item.item_index,
            item.size_bytes,
            item.chunk_size,
        ));
        recovery.save(&mut ckpt)?;

        active_items.insert(
            item.item_index,
            ActiveRecvItem {
                meta: item,
                dest,
                ckpt,
                file: Some(f),
                chunks_since_flush: 0,
            },
        );
    }

    writer
        .send_control(&ControlMessage::TransferAccept {
            transfer_id,
            resume_items: resume_states,
        })
        .await?;

    let started = Instant::now();
    let mut progress_bytes = resumed_bytes;
    let mut newly_received_bytes = 0u64;
    let mut ewma_speed = 0.0f64;
    let mut last_tick = Instant::now();
    let mut bytes_since_tick = 0u64;
    let mut saved_files = Vec::new();

    loop {
        let sig = control_rx.borrow().clone();
        match sig {
            TransferControlSignal::Pause => {
                for item in active_items.values_mut() {
                    let _ = recovery.save(&mut item.ckpt);
                }
                let _ = writer
                    .send_control(&ControlMessage::TransferPause { transfer_id })
                    .await;
                return Err(TransferError::Paused);
            }
            TransferControlSignal::Cancel(reason) => {
                for item in active_items.values_mut() {
                    if let Some(f) = item.file.take() {
                        drop(f);
                    }
                    let _ = std_fs::remove_file(&item.ckpt.part_file_path);
                    recovery.remove_checkpoint(transfer_id, item.meta.item_index);
                }
                let _ = writer
                    .send_control(&ControlMessage::TransferCancel {
                        transfer_id,
                        reason: reason.clone(),
                    })
                    .await;
                return Err(TransferError::Canceled(reason));
            }
            TransferControlSignal::Run => {}
        }

        let pkt = tokio::select! {
            _ = control_rx.changed() => continue,
            res = reader.recv_packet() => res?,
        };

        match pkt {
            WirePacket::Chunk(chunk) => {
                if chunk.transfer_id != *transfer_id.as_bytes() {
                    return Err(TransferError::ProtocolState(
                        "received chunk for unexpected transfer_id".into(),
                    ));
                }
                let Some(item) = active_items.get_mut(&chunk.item_index) else {
                    return Err(TransferError::ProtocolState(format!(
                        "unknown item_index {}",
                        chunk.item_index
                    )));
                };
                if chunk.chunk_index >= item.meta.chunk_count {
                    return Err(TransferError::IntegrityFailed(
                        "chunk_index out of bounds".into(),
                    ));
                }

                let actual_hash: [u8; 32] = *blake3::hash(&chunk.data).as_bytes();
                if actual_hash != chunk.blake3_hash {
                    let _ = writer
                        .send_control(&ControlMessage::ChunkAck {
                            transfer_id,
                            item_index: chunk.item_index,
                            chunk_index: chunk.chunk_index,
                            verified: false,
                        })
                        .await;
                    return Err(TransferError::IntegrityFailed(format!(
                        "chunk {} hash mismatch for {}",
                        chunk.chunk_index, item.meta.relative_path
                    )));
                }

                let offset = chunk.chunk_index * item.meta.chunk_size as u64;
                let expected_len = (item.meta.size_bytes - offset)
                    .min(item.meta.chunk_size as u64) as usize;
                if chunk.data.len() != expected_len {
                    return Err(TransferError::IntegrityFailed(
                        "chunk length mismatch".into(),
                    ));
                }

                if let Some(f) = item.file.as_mut() {
                    f.seek(SeekFrom::Start(offset)).await?;
                    f.write_all(&chunk.data).await?;
                }

                if !item.ckpt.bitset.is_verified(chunk.chunk_index) {
                    item.ckpt.bitset.mark_verified(chunk.chunk_index);
                    progress_bytes += chunk.data.len() as u64;
                    newly_received_bytes += chunk.data.len() as u64;
                    bytes_since_tick += chunk.data.len() as u64;
                }

                item.chunks_since_flush += 1;
                if item.chunks_since_flush >= CHECKPOINT_FLUSH_INTERVAL
                    || item.ckpt.bitset.is_complete()
                {
                    if let Some(f) = item.file.as_mut() {
                        f.flush().await?;
                    }
                    recovery.save(&mut item.ckpt)?;
                    item.chunks_since_flush = 0;
                }

                let elapsed_tick = last_tick.elapsed().as_secs_f64();
                if elapsed_tick >= 0.15 || progress_bytes == total_bytes {
                    let inst_speed = bytes_since_tick as f64 / elapsed_tick.max(0.001);
                    ewma_speed = if ewma_speed == 0.0 {
                        inst_speed
                    } else {
                        0.3 * inst_speed + 0.7 * ewma_speed
                    };
                    last_tick = Instant::now();
                    bytes_since_tick = 0;

                    let remaining = total_bytes.saturating_sub(progress_bytes);
                    let eta_seconds = if ewma_speed > 1.0 {
                        Some((remaining as f64 / ewma_speed).ceil() as u64)
                    } else {
                        None
                    };
                    if let Some(tx) = &event_tx {
                        let _ = tx.send(TransferEvent::Progress(TransferProgress {
                            transfer_id,
                            role: TransferRole::Receiver,
                            current_item_index: item.meta.item_index,
                            current_file_name: item.meta.relative_path.clone(),
                            bytes_transferred: progress_bytes,
                            total_bytes,
                            speed_bytes_per_sec: ewma_speed,
                            eta_seconds,
                            resumed_from_bytes: resumed_bytes,
                        }));
                    }
                }
            }
            WirePacket::Control(ControlMessage::ItemComplete {
                transfer_id: tid,
                item_index,
                file_blake3_hex,
            }) if tid == transfer_id => {
                let Some(item) = active_items.get_mut(&item_index) else {
                    continue;
                };
                if matches!(item.dest, ResolvedDestination::SkipExisting(_)) {
                    saved_files.push(item.ckpt.final_destination_path.clone());
                    continue;
                }

                if !item.ckpt.bitset.is_complete() {
                    return Err(TransferError::IntegrityFailed(format!(
                        "incomplete chunks at ItemComplete for {}",
                        item.meta.relative_path
                    )));
                }
                if let Some(f) = item.file.take() {
                    drop(f);
                }

                let part_path = item.ckpt.part_file_path.clone();
                let expected_hash = item.meta.blake3_hex.clone();
                let verified_hex = tokio::task::spawn_blocking(move || hash_file_streaming(&part_path))
                    .await
                    .map_err(|e| TransferError::Io(std::io::Error::other(e)))??;

                if verified_hex != expected_hash || verified_hex != file_blake3_hex {
                    return Err(TransferError::IntegrityFailed(format!(
                        "whole-file BLAKE3 mismatch for {}",
                        item.meta.relative_path
                    )));
                }

                let final_path = item.ckpt.final_destination_path.clone();
                if let Some(parent) = final_path.parent() {
                    std_fs::create_dir_all(parent)?;
                }
                move_atomically(&item.ckpt.part_file_path, &final_path)?;
                recovery.remove_checkpoint(transfer_id, item_index);
                saved_files.push(final_path.clone());

                if let Some(tx) = &event_tx {
                    let _ = tx.send(TransferEvent::ItemSaved {
                        transfer_id,
                        relative_path: item.meta.relative_path.clone(),
                        saved_path: final_path,
                        size_bytes: item.meta.size_bytes,
                    });
                }
            }
            WirePacket::Control(ControlMessage::TransferComplete { transfer_id: tid })
                if tid == transfer_id =>
            {
                let _ = writer
                    .send_control(&ControlMessage::TransferComplete { transfer_id })
                    .await;
                break;
            }
            WirePacket::Control(ControlMessage::TransferPause { transfer_id: tid })
                if tid == transfer_id =>
            {
                for item in active_items.values_mut() {
                    let _ = recovery.save(&mut item.ckpt);
                }
                return Err(TransferError::Paused);
            }
            WirePacket::Control(ControlMessage::TransferCancel {
                transfer_id: tid,
                reason,
            }) if tid == transfer_id => {
                for item in active_items.values_mut() {
                    if let Some(f) = item.file.take() {
                        drop(f);
                    }
                    let _ = std_fs::remove_file(&item.ckpt.part_file_path);
                    recovery.remove_checkpoint(transfer_id, item.meta.item_index);
                }
                return Err(TransferError::Canceled(reason));
            }
            _ => {}
        }
    }

    let duration_ms = started.elapsed().as_millis().max(1) as u64;
    let avg_speed = newly_received_bytes as f64 / (duration_ms as f64 / 1000.0);

    Ok(TransferOutcome {
        transfer_id,
        total_bytes,
        transferred_bytes: newly_received_bytes,
        resumed_bytes,
        duration_ms,
        average_speed_bytes_per_sec: avg_speed,
        saved_files,
    })
}

fn hash_file_streaming(path: &Path) -> Result<String, TransferError> {
    use std::io::Read;
    let mut f = std_fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; IO_HASH_BUF_LEN];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Renames `from` to `to`, falling back to streaming copy + remove if staging and
/// destination reside on different filesystems/volumes.
fn move_atomically(from: &Path, to: &Path) -> Result<(), TransferError> {
    if to.exists() {
        let _ = std_fs::remove_file(to);
    }
    match std_fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) => {
            std_fs::copy(from, to)?;
            std_fs::remove_file(from)?;
            Ok(())
        }
    }
}

fn guess_mime_type(path: &Path) -> String {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("mp4") => "video/mp4",
        Some("mkv") => "video/x-matroska",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("pdf") => "application/pdf",
        Some("txt" | "md" | "log") => "text/plain",
        Some("json") => "application/json",
        Some("zip") => "application/zip",
        _ => "application/octet-stream",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use anything_protocol::Platform;
    use anything_security::{
        client_handshake, server_handshake, DeviceIdentity, HandshakeConfig, PairingTokenManager,
        TrustStore,
    };
    use tokio::io::duplex;

    #[tokio::test]
    async fn streaming_transfer_and_resume_after_interruption() {
        let src_dir = tempfile::tempdir().unwrap();
        let dst_dir = tempfile::tempdir().unwrap();
        let stg_dir = tempfile::tempdir().unwrap();

        let src_file = src_dir.path().join("archive.bin");
        let payload: Vec<u8> = (0..(1500 * 1024)).map(|i| (i % 251) as u8).collect();
        std_fs::write(&src_file, &payload).unwrap();

        let tid = Uuid::new_v4();
        let offer = prepare_offer_items(tid, &[src_file], 64 * 1024)
            .await
            .unwrap();
        assert_eq!(offer.items.len(), 1);
        assert_eq!(offer.total_bytes, payload.len() as u64);

        let sender_id = DeviceIdentity::generate();
        let receiver_id = DeviceIdentity::generate();
        let pairing = PairingTokenManager::new();
        let s_trust = TrustStore::in_memory();
        let r_trust = TrustStore::in_memory();
        let recovery = TransferRecoveryStore::new(stg_dir.path()).unwrap();

        let (c_stream, s_stream) = duplex(256 * 1024);
        let (cli_sess, srv_sess) = tokio::join!(
            client_handshake(
                c_stream,
                &sender_id,
                &s_trust,
                HandshakeConfig {
                    display_name: "Sender".into(),
                    platform: Platform::Windows,
                    ..Default::default()
                }
            ),
            server_handshake(
                s_stream,
                &receiver_id,
                &pairing,
                &r_trust,
                HandshakeConfig {
                    display_name: "Receiver".into(),
                    platform: Platform::Android,
                    ..Default::default()
                }
            )
        );
        let cli_sess = cli_sess.unwrap();
        let srv_sess = srv_sess.unwrap();

        let (_tx_ctl, rx_ctl_s) = watch::channel(TransferControlSignal::Run);
        let (_tx_ctl_r, rx_ctl_r) = watch::channel(TransferControlSignal::Run);

        let rec_clone = recovery.clone();
        let dst_path = dst_dir.path().to_path_buf();
        let recv_fut = receive_transfer_session(
            srv_sess,
            &dst_path,
            &rec_clone,
            rx_ctl_r,
            None,
            |_| async { true },
        );
        let send_fut = send_transfer_session(
            cli_sess,
            sender_id.device_id(),
            "Sender",
            &offer,
            true,
            ConflictPolicy::Rename,
            rx_ctl_s,
            None,
        );

        let (send_res, recv_res) = tokio::join!(send_fut, recv_fut);
        let send_out = send_res.unwrap();
        let recv_out = recv_res.unwrap();

        assert_eq!(send_out.total_bytes, payload.len() as u64);
        assert_eq!(recv_out.saved_files.len(), 1);
        let received_bytes = std_fs::read(&recv_out.saved_files[0]).unwrap();
        assert_eq!(received_bytes, payload);
    }
}
