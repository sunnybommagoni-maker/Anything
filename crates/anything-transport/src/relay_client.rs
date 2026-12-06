use std::collections::VecDeque;
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use bytes::{Buf, BytesMut};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::TransportError;

const OUTBOUND_QUEUE_CAP: usize = 256;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RelayEnvelope {
    Register {
        room_id: String,
        role: String,
    },
    Ready {
        room_id: String,
    },
    PeerJoined {
        room_id: String,
    },
    Error {
        message: String,
    },
}

struct OutQueueInner {
    frames: VecDeque<Vec<u8>>,
    closed: bool,
    wait_reader: Option<Waker>,
    wait_writer: Option<Waker>,
}

struct OutQueue {
    inner: Mutex<OutQueueInner>,
}

impl OutQueue {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(OutQueueInner {
                frames: VecDeque::with_capacity(OUTBOUND_QUEUE_CAP),
                closed: false,
                wait_reader: None,
                wait_writer: None,
            }),
        })
    }

    async fn pop_next(&self) -> Option<Vec<u8>> {
        poll_fn(|cx| {
            let mut guard = self.inner.lock().expect("relay queue lock poisoned");
            if let Some(frame) = guard.frames.pop_front() {
                if let Some(w) = guard.wait_writer.take() {
                    w.wake();
                }
                return Poll::Ready(Some(frame));
            }
            if guard.closed {
                return Poll::Ready(None);
            }
            guard.wait_reader = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }

    fn close(&self) {
        let mut guard = self.inner.lock().expect("relay queue lock poisoned");
        guard.closed = true;
        if let Some(w) = guard.wait_reader.take() {
            w.wake();
        }
        if let Some(w) = guard.wait_writer.take() {
            w.wake();
        }
    }
}

/// Optional relay client connecting over WebSocket to `services/relay`.
///
/// The relay only routes opaque binary frames; end-to-end `anything-security`
/// handshake and ChaCha20-Poly1305 encryption run *inside* [`RelayTunnelStream`].
#[derive(Clone, Default)]
pub struct RelayClient;

impl RelayClient {
    pub fn new() -> Self {
        Self
    }

    pub async fn connect_room(
        &self,
        relay_ws_url: &str,
        room_id: &str,
        role: &str,
    ) -> Result<RelayTunnelStream, TransportError> {
        let (ws_stream, _) = connect_async(relay_ws_url)
            .await
            .map_err(|e| TransportError::Relay(format!("relay websocket connect failed: {e}")))?;
        let (mut sink, mut stream) = ws_stream.split();

        let reg = serde_json::to_string(&RelayEnvelope::Register {
            room_id: room_id.to_string(),
            role: role.to_string(),
        })
        .map_err(|e| TransportError::Relay(e.to_string()))?;

        sink.send(Message::Text(reg.into()))
            .await
            .map_err(|e| TransportError::Relay(e.to_string()))?;

        // Wait for Ready or PeerJoined acknowledgement.
        loop {
            match stream.next().await {
                Some(Ok(Message::Text(txt))) => {
                    if let Ok(env) = serde_json::from_str::<RelayEnvelope>(&txt) {
                        match env {
                            RelayEnvelope::Ready { .. } | RelayEnvelope::PeerJoined { .. } => break,
                            RelayEnvelope::Error { message } => {
                                return Err(TransportError::Relay(message))
                            }
                            RelayEnvelope::Register { .. } => {}
                        }
                    }
                }
                Some(Ok(Message::Close(_))) | None => {
                    return Err(TransportError::Relay(
                        "relay closed before room registration completed".into(),
                    ))
                }
                Some(Err(e)) => return Err(TransportError::Relay(e.to_string())),
                Some(Ok(_)) => {}
            }
        }

        let out_queue = OutQueue::new();
        let out_queue_writer = Arc::clone(&out_queue);
        let (tx_in, rx_in) = mpsc::channel::<std::io::Result<Vec<u8>>>(OUTBOUND_QUEUE_CAP);

        tokio::spawn(async move {
            let mut ping_ticker = tokio::time::interval(std::time::Duration::from_secs(15));
            ping_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    maybe_bytes = out_queue_writer.pop_next() => {
                        match maybe_bytes {
                            Some(bytes) => {
                                if sink.send(Message::Binary(bytes.into())).await.is_err() {
                                    break;
                                }
                            }
                            None => break,
                        }
                    }
                    _ = ping_ticker.tick() => {
                        if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                            break;
                        }
                    }
                }
            }
            out_queue_writer.close();
            let _ = sink.close().await;
        });

        let out_queue_reader = Arc::clone(&out_queue);
        tokio::spawn(async move {
            while let Some(item) = stream.next().await {
                match item {
                    Ok(Message::Binary(data)) => {
                        if tx_in.send(Ok(data.to_vec())).await.is_err() {
                            break;
                        }
                    }
                    Ok(Message::Close(_)) => break,
                    Ok(Message::Text(txt)) => {
                        if let Ok(RelayEnvelope::Error { message }) =
                            serde_json::from_str::<RelayEnvelope>(&txt)
                        {
                            let _ = tx_in
                                .send(Err(std::io::Error::other(message)))
                                .await;
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        let _ = tx_in
                            .send(Err(std::io::Error::other(e.to_string())))
                            .await;
                        break;
                    }
                }
            }
            out_queue_reader.close();
        });

        Ok(RelayTunnelStream {
            rx: rx_in,
            out_queue,
            read_buf: BytesMut::new(),
        })
    }
}

/// Bridges a WebSocket binary relay room into `AsyncRead + AsyncWrite`
/// so `EncryptedSession` operates identically over direct TCP or Relay.
pub struct RelayTunnelStream {
    rx: mpsc::Receiver<std::io::Result<Vec<u8>>>,
    out_queue: Arc<OutQueue>,
    read_buf: BytesMut,
}

impl Drop for RelayTunnelStream {
    fn drop(&mut self) {
        self.out_queue.close();
    }
}

impl AsyncRead for RelayTunnelStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        if !self.read_buf.is_empty() {
            let to_copy = self.read_buf.len().min(buf.remaining());
            buf.put_slice(&self.read_buf[..to_copy]);
            self.read_buf.advance(to_copy);
            return Poll::Ready(Ok(()));
        }

        match Pin::new(&mut self.rx).poll_recv(cx) {
            Poll::Ready(Some(Ok(chunk))) => {
                if chunk.is_empty() {
                    return Poll::Ready(Ok(()));
                }
                let to_copy = chunk.len().min(buf.remaining());
                buf.put_slice(&chunk[..to_copy]);
                if to_copy < chunk.len() {
                    self.read_buf.extend_from_slice(&chunk[to_copy..]);
                }
                Poll::Ready(Ok(()))
            }
            Poll::Ready(Some(Err(e))) => Poll::Ready(Err(e)),
            Poll::Ready(None) => Poll::Ready(Ok(())), // EOF
            Poll::Pending => Poll::Pending,
        }
    }
}

impl AsyncWrite for RelayTunnelStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let mut guard = self
            .out_queue
            .inner
            .lock()
            .expect("relay queue lock poisoned");
        if guard.closed {
            return Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "relay stream closed",
            )));
        }
        if guard.frames.len() >= OUTBOUND_QUEUE_CAP {
            guard.wait_writer = Some(cx.waker().clone());
            return Poll::Pending;
        }
        guard.frames.push_back(buf.to_vec());
        if let Some(w) = guard.wait_reader.take() {
            w.wake();
        }
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.out_queue.close();
        Poll::Ready(Ok(()))
    }
}
