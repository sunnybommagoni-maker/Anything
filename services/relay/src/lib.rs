//! Optional encrypted-tunnel WebSocket relay server.
//!
//! Only used as fallback when direct LAN/P2P connections fail. The relay forwards
//! opaque ciphertext frames without access to handshake or session keys.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Mutex};
use tokio_tungstenite::{accept_async, tungstenite::Message};
use tracing::{info, warn};

const MAX_RELAY_FRAME_BYTES: usize = 9 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct RelayConfig {
    pub max_connects_per_window: u32,
    pub window: Duration,
    pub max_rooms: usize,
}

impl Default for RelayConfig {
    fn default() -> Self {
        Self {
            max_connects_per_window: 30,
            window: Duration::from_secs(10),
            max_rooms: 5_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum RelayEnvelope {
    Register { room_id: String, role: String },
    Ready { room_id: String },
    PeerJoined { room_id: String },
    Error { message: String },
}

struct RelayPeer {
    role: String,
    tx: mpsc::Sender<Vec<u8>>,
}

struct IpWindow {
    count: u32,
    start: Instant,
}

struct RelayState {
    rooms: HashMap<String, Vec<RelayPeer>>,
    rate: HashMap<IpAddr, IpWindow>,
    cfg: RelayConfig,
}

impl RelayState {
    fn allow(&mut self, ip: IpAddr) -> bool {
        let now = Instant::now();
        let w = self.rate.entry(ip).or_insert(IpWindow {
            count: 0,
            start: now,
        });
        if now.duration_since(w.start) >= self.cfg.window {
            w.count = 0;
            w.start = now;
        }
        w.count += 1;
        w.count <= self.cfg.max_connects_per_window
    }
}

pub async fn start_relay_server(
    bind_addr: &str,
    cfg: RelayConfig,
) -> std::io::Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind(bind_addr).await?;
    let addr = listener.local_addr()?;
    let state = Arc::new(Mutex::new(RelayState {
        rooms: HashMap::new(),
        rate: HashMap::new(),
        cfg,
    }));

    let handle = tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, peer_addr)) => {
                    let st = Arc::clone(&state);
                    tokio::spawn(async move {
                        if let Err(e) = handle_relay_conn(stream, peer_addr, st).await {
                            warn!("relay connection closed ({peer_addr}): {e}");
                        }
                    });
                }
                Err(e) => {
                    warn!("relay accept error: {e}");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
    });

    info!("Anything relay server listening on {addr}");
    Ok((addr, handle))
}

async fn handle_relay_conn(
    stream: TcpStream,
    peer_addr: SocketAddr,
    state: Arc<Mutex<RelayState>>,
) -> Result<(), String> {
    {
        let mut guard = state.lock().await;
        if !guard.allow(peer_addr.ip()) {
            return Err("rate limit exceeded".into());
        }
    }

    let ws = accept_async(stream).await.map_err(|e| e.to_string())?;
    let (mut sink, mut rx) = ws.split();

    // First message must be Register.
    let (room_id, role) = match rx.next().await {
        Some(Ok(Message::Text(txt))) => match serde_json::from_str::<RelayEnvelope>(&txt) {
            Ok(RelayEnvelope::Register { room_id, role }) if !room_id.is_empty() => (room_id, role),
            _ => {
                let err = serde_json::to_string(&RelayEnvelope::Error {
                    message: "expected Register envelope".into(),
                })
                .unwrap_or_default();
                let _ = sink.send(Message::Text(err.into())).await;
                return Err("invalid register envelope".into());
            }
        },
        _ => return Err("closed before register".into()),
    };

    let (tx_bin, mut rx_bin) = mpsc::channel::<Vec<u8>>(256);
    let peer_count = {
        let mut guard = state.lock().await;
        if guard.rooms.len() >= guard.cfg.max_rooms && !guard.rooms.contains_key(&room_id) {
            let err = serde_json::to_string(&RelayEnvelope::Error {
                message: "relay room limit reached".into(),
            })
            .unwrap_or_default();
            let _ = sink.send(Message::Text(err.into())).await;
            return Err("room limit".into());
        }
        let peers = guard.rooms.entry(room_id.clone()).or_default();
        // Allow replacing a stale peer with the same role when reconnecting after abrupt drop.
        if peers.len() >= 2 && !peers.iter().any(|p| p.role == role) {
            let err = serde_json::to_string(&RelayEnvelope::Error {
                message: "relay room full".into(),
            })
            .unwrap_or_default();
            let _ = sink.send(Message::Text(err.into())).await;
            return Err("room full".into());
        }
        peers.retain(|p| p.role != role);
        peers.push(RelayPeer {
            role: role.clone(),
            tx: tx_bin,
        });
        peers.len()
    };

    let ready = if peer_count >= 2 {
        RelayEnvelope::PeerJoined {
            room_id: room_id.clone(),
        }
    } else {
        RelayEnvelope::Ready {
            room_id: room_id.clone(),
        }
    };
    sink.send(Message::Text(
        serde_json::to_string(&ready).unwrap_or_default().into(),
    ))
    .await
    .map_err(|e| e.to_string())?;

    let writer = tokio::spawn(async move {
        while let Some(bytes) = rx_bin.recv().await {
            if sink.send(Message::Binary(bytes.into())).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    while let Some(item) = rx.next().await {
        match item {
            Ok(Message::Binary(data)) => {
                if data.len() > MAX_RELAY_FRAME_BYTES {
                    break;
                }
                let target_tx = {
                    let guard = state.lock().await;
                    guard
                        .rooms
                        .get(&room_id)
                        .and_then(|peers| peers.iter().find(|p| p.role != role).map(|p| p.tx.clone()))
                };
                if let Some(tx) = target_tx {
                    if tx.send(data.to_vec()).await.is_err() {
                        break;
                    }
                }
            }
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => {}
        }
    }

    let mut guard = state.lock().await;
    // Remove the room and drop peer senders so the counterpart receives EOF/Close immediately.
    guard.rooms.remove(&room_id);
    writer.abort();
    Ok(())
}
