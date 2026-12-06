//! Optional WebSocket signaling & temporary short-code rendezvous server.
//! Never required for ordinary local LAN transfers. Includes per-IP rate limiting.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Mutex};
use tokio_tungstenite::{accept_async, tungstenite::Message};
use tracing::{info, warn};

#[derive(Debug, Clone)]
pub struct RateLimitConfig {
    pub max_requests_per_window: u32,
    pub window: Duration,
    pub max_rooms: usize,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            max_requests_per_window: 60,
            window: Duration::from_secs(10),
            max_rooms: 10_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SignalingMessage {
    JoinRoom {
        room_id: String,
        peer_id: String,
        display_name: String,
        platform: String,
    },
    Signal {
        room_id: String,
        from_peer_id: String,
        to_peer_id: Option<String>,
        payload: serde_json::Value,
    },
    RegisterCode {
        code: String,
        pairing_uri: String,
        ttl_secs: i64,
    },
    CodeRegistered {
        code: String,
        expires_at_unix_ms: i64,
    },
    LookupCode {
        code: String,
    },
    CodeResolved {
        code: String,
        pairing_uri: Option<String>,
    },
    PeerJoined {
        room_id: String,
        peer_id: String,
        display_name: String,
        platform: String,
    },
    PeerLeft {
        room_id: String,
        peer_id: String,
    },
    RoomPeers {
        room_id: String,
        peers: Vec<RoomPeerInfo>,
    },
    RateLimited {
        retry_after_secs: u64,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomPeerInfo {
    pub peer_id: String,
    pub display_name: String,
    pub platform: String,
}

struct RoomMember {
    info: RoomPeerInfo,
    tx: mpsc::UnboundedSender<String>,
}

struct CodeRecord {
    pairing_uri: String,
    expires_at_unix_ms: i64,
}

struct IpWindow {
    count: u32,
    window_start: Instant,
}

struct SignalingState {
    rooms: HashMap<String, Vec<RoomMember>>,
    codes: HashMap<String, CodeRecord>,
    rate_limits: HashMap<IpAddr, IpWindow>,
    cfg: RateLimitConfig,
}

impl SignalingState {
    fn allow_request(&mut self, ip: IpAddr) -> bool {
        let now = Instant::now();
        let entry = self.rate_limits.entry(ip).or_insert(IpWindow {
            count: 0,
            window_start: now,
        });
        if now.duration_since(entry.window_start) >= self.cfg.window {
            entry.count = 0;
            entry.window_start = now;
        }
        entry.count += 1;
        entry.count <= self.cfg.max_requests_per_window
    }
}

pub async fn start_signaling_server(
    bind_addr: &str,
    rate_cfg: RateLimitConfig,
) -> std::io::Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind(bind_addr).await?;
    let addr = listener.local_addr()?;
    let state = Arc::new(Mutex::new(SignalingState {
        rooms: HashMap::new(),
        codes: HashMap::new(),
        rate_limits: HashMap::new(),
        cfg: rate_cfg,
    }));

    let handle = tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, peer_addr)) => {
                    let st = Arc::clone(&state);
                    tokio::spawn(async move {
                        if let Err(e) = handle_conn(stream, peer_addr, st).await {
                            warn!("signaling connection closed ({peer_addr}): {e}");
                        }
                    });
                }
                Err(e) => {
                    warn!("signaling accept error: {e}");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
    });

    info!("Anything signaling listening on {addr}");
    Ok((addr, handle))
}

async fn handle_conn(
    stream: TcpStream,
    peer_addr: SocketAddr,
    state: Arc<Mutex<SignalingState>>,
) -> Result<(), String> {
    let ws = accept_async(stream).await.map_err(|e| e.to_string())?;
    let (mut sink, mut rx) = ws.split();
    let (tx_out, mut rx_out) = mpsc::unbounded_channel::<String>();

    let writer = tokio::spawn(async move {
        while let Some(txt) = rx_out.recv().await {
            if sink.send(Message::Text(txt.into())).await.is_err() {
                break;
            }
        }
    });

    let mut joined_rooms: Vec<(String, String)> = Vec::new();
    let ip = peer_addr.ip();

    while let Some(item) = rx.next().await {
        let Ok(msg) = item else { break };
        let Message::Text(txt) = msg else { continue };
        if txt.len() > 64 * 1024 {
            let _ = tx_out.send(
                serde_json::to_string(&SignalingMessage::Error {
                    message: "message exceeds 64 KiB cap".into(),
                })
                .unwrap_or_default(),
            );
            continue;
        }

        {
            let mut guard = state.lock().await;
            if !guard.allow_request(ip) {
                let retry = guard.cfg.window.as_secs().max(1);
                let _ = tx_out.send(
                    serde_json::to_string(&SignalingMessage::RateLimited {
                        retry_after_secs: retry,
                    })
                    .unwrap_or_default(),
                );
                continue;
            }
        }

        let Ok(parsed) = serde_json::from_str::<SignalingMessage>(&txt) else {
            let _ = tx_out.send(
                serde_json::to_string(&SignalingMessage::Error {
                    message: "invalid signaling JSON".into(),
                })
                .unwrap_or_default(),
            );
            continue;
        };

        match parsed {
            SignalingMessage::JoinRoom {
                room_id,
                peer_id,
                display_name,
                platform,
            } => {
                let mut guard = state.lock().await;
                if guard.rooms.len() >= guard.cfg.max_rooms && !guard.rooms.contains_key(&room_id) {
                    let _ = tx_out.send(
                        serde_json::to_string(&SignalingMessage::Error {
                            message: "signaling room capacity exceeded".into(),
                        })
                        .unwrap_or_default(),
                    );
                    continue;
                }
                let room = guard.rooms.entry(room_id.clone()).or_default();
                let existing: Vec<RoomPeerInfo> = room.iter().map(|m| m.info.clone()).collect();
                let joined_notice = serde_json::to_string(&SignalingMessage::PeerJoined {
                    room_id: room_id.clone(),
                    peer_id: peer_id.clone(),
                    display_name: display_name.clone(),
                    platform: platform.clone(),
                })
                .unwrap_or_default();
                for member in room.iter() {
                    let _ = member.tx.send(joined_notice.clone());
                }
                room.retain(|m| m.info.peer_id != peer_id);
                room.push(RoomMember {
                    info: RoomPeerInfo {
                        peer_id: peer_id.clone(),
                        display_name,
                        platform,
                    },
                    tx: tx_out.clone(),
                });
                joined_rooms.push((room_id.clone(), peer_id));
                let _ = tx_out.send(
                    serde_json::to_string(&SignalingMessage::RoomPeers {
                        room_id,
                        peers: existing,
                    })
                    .unwrap_or_default(),
                );
            }
            SignalingMessage::Signal {
                room_id,
                from_peer_id,
                to_peer_id,
                payload,
            } => {
                let guard = state.lock().await;
                if let Some(room) = guard.rooms.get(&room_id) {
                    let out = serde_json::to_string(&SignalingMessage::Signal {
                        room_id,
                        from_peer_id: from_peer_id.clone(),
                        to_peer_id: to_peer_id.clone(),
                        payload,
                    })
                    .unwrap_or_default();
                    for member in room {
                        if member.info.peer_id == from_peer_id {
                            continue;
                        }
                        if let Some(target) = &to_peer_id {
                            if &member.info.peer_id != target {
                                continue;
                            }
                        }
                        let _ = member.tx.send(out.clone());
                    }
                }
            }
            SignalingMessage::RegisterCode {
                code,
                pairing_uri,
                ttl_secs,
            } => {
                let now_ms = Utc::now().timestamp_millis();
                let ttl_ms = ttl_secs.clamp(15, 900) * 1000;
                let expires_at_unix_ms = now_ms + ttl_ms;
                let norm = code.to_ascii_uppercase();
                let mut guard = state.lock().await;
                guard.codes.retain(|_, v| v.expires_at_unix_ms > now_ms);
                guard.codes.insert(
                    norm.clone(),
                    CodeRecord {
                        pairing_uri,
                        expires_at_unix_ms,
                    },
                );
                let _ = tx_out.send(
                    serde_json::to_string(&SignalingMessage::CodeRegistered {
                        code: norm,
                        expires_at_unix_ms,
                    })
                    .unwrap_or_default(),
                );
            }
            SignalingMessage::LookupCode { code } => {
                let now_ms = Utc::now().timestamp_millis();
                let mut guard = state.lock().await;
                guard.codes.retain(|_, v| v.expires_at_unix_ms > now_ms);
                let found = guard
                    .codes
                    .get(&code.to_ascii_uppercase())
                    .map(|c| c.pairing_uri.clone());
                let _ = tx_out.send(
                    serde_json::to_string(&SignalingMessage::CodeResolved {
                        code,
                        pairing_uri: found,
                    })
                    .unwrap_or_default(),
                );
            }
            _ => {}
        }
    }

    let mut guard = state.lock().await;
    for (room_id, peer_id) in joined_rooms {
        if let Some(room) = guard.rooms.get_mut(&room_id) {
            room.retain(|m| m.info.peer_id != peer_id);
            let notice = serde_json::to_string(&SignalingMessage::PeerLeft {
                room_id: room_id.clone(),
                peer_id,
            })
            .unwrap_or_default();
            for m in room.iter() {
                let _ = m.tx.send(notice.clone());
            }
            if room.is_empty() {
                guard.rooms.remove(&room_id);
            }
        }
    }

    writer.abort();
    Ok(())
}
