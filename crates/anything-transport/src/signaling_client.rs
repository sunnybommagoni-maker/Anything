use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::TransportError;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum SignalingEnvelope {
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
    Error {
        message: String,
    },
}

/// Optional signaling client for resolving short pairing codes across the internet (`ws://` or `wss://`).
#[derive(Clone, Default)]
pub struct SignalingClient;

impl SignalingClient {
    pub fn new() -> Self {
        Self
    }

    pub async fn register_code(
        &self,
        signaling_ws_url: &str,
        code: &str,
        pairing_uri: &str,
        ttl_secs: i64,
    ) -> Result<i64, TransportError> {
        let (ws_stream, _) = connect_async(signaling_ws_url)
            .await
            .map_err(|e| TransportError::Relay(format!("signaling connect failed: {e}")))?;
        let (mut sink, mut stream) = ws_stream.split();
        let req = serde_json::to_string(&SignalingEnvelope::RegisterCode {
            code: code.to_ascii_uppercase(),
            pairing_uri: pairing_uri.to_string(),
            ttl_secs,
        })
        .map_err(|e| TransportError::Relay(e.to_string()))?;

        sink.send(Message::Text(req.into()))
            .await
            .map_err(|e| TransportError::Relay(e.to_string()))?;

        let mut exp_out = None;
        while let Some(item) = stream.next().await {
            match item {
                Ok(Message::Text(txt)) => {
                    if let Ok(env) = serde_json::from_str::<SignalingEnvelope>(&txt) {
                        match env {
                            SignalingEnvelope::CodeRegistered {
                                expires_at_unix_ms, ..
                            } => {
                                exp_out = Some(expires_at_unix_ms);
                                break;
                            }
                            SignalingEnvelope::Error { message } => {
                                return Err(TransportError::Relay(message))
                            }
                            _ => {}
                        }
                    }
                }
                Ok(Message::Close(_)) => break,
                Err(e) => return Err(TransportError::Relay(e.to_string())),
                _ => {}
            }
        }
        let _ = sink.close().await;
        Ok(exp_out.unwrap_or(0))
    }

    pub async fn lookup_code(
        &self,
        signaling_ws_url: &str,
        code: &str,
    ) -> Result<Option<String>, TransportError> {
        let (ws_stream, _) = connect_async(signaling_ws_url)
            .await
            .map_err(|e| TransportError::Relay(format!("signaling connect failed: {e}")))?;
        let (mut sink, mut stream) = ws_stream.split();
        let req = serde_json::to_string(&SignalingEnvelope::LookupCode {
            code: code.to_ascii_uppercase(),
        })
        .map_err(|e| TransportError::Relay(e.to_string()))?;

        sink.send(Message::Text(req.into()))
            .await
            .map_err(|e| TransportError::Relay(e.to_string()))?;

        while let Some(item) = stream.next().await {
            match item {
                Ok(Message::Text(txt)) => {
                    if let Ok(env) = serde_json::from_str::<SignalingEnvelope>(&txt) {
                        match env {
                            SignalingEnvelope::CodeResolved { pairing_uri, .. } => {
                                let _ = sink.close().await;
                                return Ok(pairing_uri);
                            }
                            SignalingEnvelope::Error { message } => {
                                return Err(TransportError::Relay(message))
                            }
                            _ => {}
                        }
                    }
                }
                Ok(Message::Close(_)) => break,
                Err(e) => return Err(TransportError::Relay(e.to_string())),
                _ => {}
            }
        }
        Ok(None)
    }
}
