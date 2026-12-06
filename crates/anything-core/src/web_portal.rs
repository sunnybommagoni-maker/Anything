use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};
use url::form_urlencoded;
use uuid::Uuid;

use anything_discovery::local_ipv4_addrs;
use anything_protocol::sanitize_relative_path;
use anything_security::{resolve_safe_destination, ResolvedDestination};
use anything_transfer::TransferRole;

use crate::{
    clipboard::{ClipboardDirection, ClipboardSharing},
    config::AnythingConfig,
    history::{HistoryStatus, TransferHistory, TransferHistoryEntry},
    node::CoreEvent,
    notifications::{AppNotification, NotificationKind, NotificationManager},
    CoreError,
};
use tokio::sync::broadcast;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const STREAM_BUF_BYTES: usize = 512 * 1024;
const MAX_UPLOAD_BYTES: u64 = 16 * 1024 * 1024 * 1024; // 16 GiB safety cap

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserShareFileInfo {
    pub index: usize,
    pub relative_path: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct BrowserShareItem {
    pub relative_path: String,
    pub source_path: PathBuf,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserShareSummary {
    pub token: String,
    pub urls: Vec<String>,
    pub mode: String,
    pub items: Vec<BrowserShareFileInfo>,
    pub total_bytes: u64,
    pub expires_at_unix_ms: i64,
}

#[derive(Clone)]
struct StagedShareEntry {
    mode: String,
    items: Vec<BrowserShareItem>,
    expires_at_unix_ms: i64,
}

#[derive(Clone)]
pub struct WebPortalServer {
    shares: Arc<RwLock<HashMap<String, StagedShareEntry>>>,
    config: Arc<RwLock<AnythingConfig>>,
    history: TransferHistory,
    clipboard: ClipboardSharing,
    notifications: NotificationManager,
    events_tx: broadcast::Sender<CoreEvent>,
    local_device_id: String,
    bound_port: Arc<RwLock<Option<u16>>>,
}

impl WebPortalServer {
    pub fn new(
        config: Arc<RwLock<AnythingConfig>>,
        history: TransferHistory,
        clipboard: ClipboardSharing,
        notifications: NotificationManager,
        events_tx: broadcast::Sender<CoreEvent>,
        local_device_id: String,
    ) -> Self {
        Self {
            shares: Arc::new(RwLock::new(HashMap::new())),
            config,
            history,
            clipboard,
            notifications,
            events_tx,
            local_device_id,
            bound_port: Arc::new(RwLock::new(None)),
        }
    }

    pub fn bound_port(&self) -> Option<u16> {
        *self.bound_port.read().expect("portal port lock")
    }

    pub async fn start(self: &Arc<Self>, cancel: CancellationToken) -> Result<u16, CoreError> {
        let port = self.config.read().expect("config lock").web_portal_port;
        let bind_primary = format!("0.0.0.0:{port}");
        let listener = match TcpListener::bind(&bind_primary).await {
            Ok(l) => l,
            Err(_) => TcpListener::bind("0.0.0.0:0").await?,
        };
        let actual_port = listener.local_addr()?.port();
        *self.bound_port.write().expect("portal port lock") = Some(actual_port);

        let srv = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((stream, addr)) => {
                                let _ = stream.set_nodelay(true);
                                let me = Arc::clone(&srv);
                                tokio::spawn(async move {
                                    if let Err(err) = me.handle_http(stream, addr).await {
                                        debug!("web portal connection closed: {err}");
                                    }
                                });
                            }
                            Err(e) => {
                                warn!("web portal accept error: {e}");
                                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                            }
                        }
                    }
                }
            }
        });
        Ok(actual_port)
    }

    pub fn create_share(
        &self,
        paths: &[PathBuf],
        ttl_secs: i64,
    ) -> Result<BrowserShareSummary, CoreError> {
        self.create_share_with_external(paths, ttl_secs, None)
    }

    pub fn create_share_with_external(
        &self,
        paths: &[PathBuf],
        ttl_secs: i64,
        wan_ip: Option<&str>,
    ) -> Result<BrowserShareSummary, CoreError> {
        let port = self.bound_port().ok_or_else(|| {
            CoreError::InvalidConfig("Browser Share Portal is disabled in Settings".into())
        })?;

        let mut items = Vec::new();
        let mut total_bytes = 0u64;
        for p in paths {
            collect_browser_items(p, &mut items, &mut total_bytes)?;
        }
        let mode = if items.is_empty() {
            "receive".to_string()
        } else {
            "send_and_receive".to_string()
        };

        let token = format!(
            "{}{}",
            Uuid::new_v4().simple(),
            Uuid::new_v4().simple()
        )[..24]
            .to_string();
        let now_ms = Utc::now().timestamp_millis();
        let expires_at_unix_ms = now_ms + ttl_secs.clamp(60, 86_400) * 1000;

        let infos: Vec<BrowserShareFileInfo> = items
            .iter()
            .enumerate()
            .map(|(index, it)| BrowserShareFileInfo {
                index,
                relative_path: it.relative_path.clone(),
                size_bytes: it.size_bytes,
            })
            .collect();

        {
            let mut guard = self.shares.write().expect("shares lock");
            guard.retain(|_, v| v.expires_at_unix_ms > now_ms);
            guard.insert(
                token.clone(),
                StagedShareEntry {
                    mode: mode.clone(),
                    items,
                    expires_at_unix_ms,
                },
            );
        }

        let mut urls: Vec<String> = local_ipv4_addrs(port)
            .into_iter()
            .map(|addr| format!("http://{addr}/?token={token}"))
            .collect();
        if let Some(ext_ip) = wan_ip {
            let wan_url = format!("http://{ext_ip}:{port}/?token={token}");
            if !urls.contains(&wan_url) {
                urls.push(wan_url);
            }
        }
        if urls.is_empty() {
            urls.push(format!("http://127.0.0.1:{port}/?token={token}"));
        }

        Ok(BrowserShareSummary {
            token,
            urls,
            mode,
            items: infos,
            total_bytes,
            expires_at_unix_ms,
        })
    }

    async fn handle_http(&self, mut stream: TcpStream, _addr: SocketAddr) -> std::io::Result<()> {
        let mut buf = Vec::with_capacity(4096);
        let mut tmp = [0u8; 2048];
        let header_end;
        loop {
            let n = stream.read(&mut tmp).await?;
            if n == 0 {
                return Ok(());
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(pos) = find_header_end(&buf) {
                header_end = pos;
                break;
            }
            if buf.len() > MAX_HEADER_BYTES {
                write_simple_response(&mut stream, "431 Request Header Fields Too Large", "text/plain", b"Headers too large").await?;
                return Ok(());
            }
        }

        let header_str = String::from_utf8_lossy(&buf[..header_end]);
        let body_prefix = &buf[(header_end + 4)..];
        let mut lines = header_str.lines();
        let req_line = lines.next().unwrap_or("");
        let mut parts = req_line.split_whitespace();
        let method = parts.next().unwrap_or("GET");
        let target = parts.next().unwrap_or("/");

        let mut content_length: usize = 0;
        let mut range_hdr: Option<String> = None;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("content-length") {
                    content_length = v.trim().parse().unwrap_or(0);
                } else if k.trim().eq_ignore_ascii_case("range") {
                    range_hdr = Some(v.trim().to_string());
                }
            }
        }

        if method == "OPTIONS" {
            return write_simple_response(&mut stream, "204 No Content", "text/plain", b"").await;
        }

        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let params: HashMap<String, String> = form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect();

        if method == "GET" && path == "/" {
            let html = portal_html();
            return write_simple_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                html.as_bytes(),
            )
            .await;
        }

        let Some(token) = params.get("token") else {
            return write_simple_response(&mut stream, "401 Unauthorized", "text/plain", b"Missing token").await;
        };
        let entry_opt = {
            let now = Utc::now().timestamp_millis();
            let guard = self.shares.read().expect("shares lock");
            guard
                .get(token)
                .filter(|e| e.expires_at_unix_ms > now)
                .cloned()
        };
        let Some(entry) = entry_opt else {
            return write_simple_response(
                &mut stream,
                "404 Not Found",
                "text/plain",
                b"Share link expired or invalid. Generate a new link from Anything.",
            )
            .await;
        };

        match (method, path) {
            ("GET", "/api/info") => {
                let device_name = self.config.read().expect("config lock").device_name.clone();
                let payload = serde_json::json!({
                    "device_name": device_name,
                    "mode": entry.mode,
                    "expires_at_unix_ms": entry.expires_at_unix_ms,
                    "items": entry.items.iter().enumerate().map(|(i, it)| serde_json::json!({
                        "index": i,
                        "relative_path": it.relative_path,
                        "size_bytes": it.size_bytes,
                    })).collect::<Vec<_>>(),
                })
                .to_string();
                write_simple_response(
                    &mut stream,
                    "200 OK",
                    "application/json; charset=utf-8",
                    payload.as_bytes(),
                )
                .await
            }
            ("GET", "/api/download") => {
                let idx = params
                    .get("idx")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(usize::MAX);
                let Some(item) = entry.items.get(idx) else {
                    return write_simple_response(&mut stream, "404 Not Found", "text/plain", b"File not found").await;
                };
                let mut f = File::open(&item.source_path).await?;
                let meta_len = f.metadata().await?.len();
                let clean_name = item
                    .relative_path
                    .split('/')
                    .last()
                    .unwrap_or("file.bin")
                    .replace(['"', '\r', '\n', '\\'], "_");

                let (start, end, is_partial) = parse_http_range(range_hdr.as_deref(), meta_len);
                if start > end || end >= meta_len && meta_len > 0 {
                    return write_simple_response(&mut stream, "416 Range Not Satisfiable", "text/plain", b"Invalid Range").await;
                }
                let slice_len = if meta_len == 0 { 0 } else { end - start + 1 };
                if start > 0 {
                    f.seek(std::io::SeekFrom::Start(start)).await?;
                }
                let hdr = if is_partial && meta_len > 0 {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nAccess-Control-Allow-Origin: *\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{meta_len}\r\nContent-Type: application/octet-stream\r\nContent-Length: {slice_len}\r\nContent-Disposition: attachment; filename=\"{clean_name}\"\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
                    )
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nAccept-Ranges: bytes\r\nContent-Type: application/octet-stream\r\nContent-Length: {meta_len}\r\nContent-Disposition: attachment; filename=\"{clean_name}\"\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
                    )
                };
                stream.write_all(hdr.as_bytes()).await?;
                let mut io_buf = vec![0u8; STREAM_BUF_BYTES];
                let mut remaining = slice_len;
                while remaining > 0 {
                    let max_r = (remaining as usize).min(io_buf.len());
                    let n = f.read(&mut io_buf[..max_r]).await?;
                    if n == 0 {
                        break;
                    }
                    stream.write_all(&io_buf[..n]).await?;
                    remaining -= n as u64;
                }
                stream.flush().await
            }
            ("POST", "/api/upload") => {
                let raw_name = params
                    .get("name")
                    .map(|s| s.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("uploaded_file.bin");
                let Ok(clean_rel) = sanitize_relative_path(raw_name) else {
                    return write_simple_response(&mut stream, "400 Bad Request", "text/plain", b"Unsafe filename rejected").await;
                };
                if (content_length as u64) > MAX_UPLOAD_BYTES {
                    return write_simple_response(&mut stream, "413 Payload Too Large", "text/plain", b"Upload exceeds limit").await;
                }
                let cfg = self.config.read().expect("config lock").clone();
                let staging_dir = cfg.data_dir.join("staging");
                std::fs::create_dir_all(&staging_dir)?;
                std::fs::create_dir_all(&cfg.download_dir)?;
                let tmp_path = staging_dir.join(format!("web_{}.part", Uuid::new_v4().simple()));

                let started = Instant::now();
                let mut out_file = File::create(&tmp_path).await?;
                let prefix_take = body_prefix.len().min(content_length);
                out_file.write_all(&body_prefix[..prefix_take]).await?;
                let mut remaining = content_length.saturating_sub(prefix_take);
                let mut io_buf = vec![0u8; STREAM_BUF_BYTES];
                while remaining > 0 {
                    let to_read = remaining.min(io_buf.len());
                    let n = stream.read(&mut io_buf[..to_read]).await?;
                    if n == 0 {
                        let _ = std::fs::remove_file(&tmp_path);
                        return write_simple_response(&mut stream, "400 Bad Request", "text/plain", b"Upload truncated").await;
                    }
                    out_file.write_all(&io_buf[..n]).await?;
                    remaining -= n;
                }
                out_file.flush().await?;
                drop(out_file);

                let final_path = match resolve_safe_destination(&cfg.download_dir, &clean_rel, cfg.conflict_policy) {
                    Ok(ResolvedDestination::WriteTo(p)) => p,
                    Ok(ResolvedDestination::SkipExisting(p)) => {
                        let _ = std::fs::remove_file(&tmp_path);
                        let resp = serde_json::json!({ "saved": p.to_string_lossy(), "skipped": true }).to_string();
                        return write_simple_response(&mut stream, "200 OK", "application/json", resp.as_bytes()).await;
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&tmp_path);
                        return write_simple_response(&mut stream, "400 Bad Request", "text/plain", e.to_string().as_bytes()).await;
                    }
                };
                if let Some(parent) = final_path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                if std::fs::rename(&tmp_path, &final_path).is_err() {
                    std::fs::copy(&tmp_path, &final_path)?;
                    let _ = std::fs::remove_file(&tmp_path);
                }

                let ms = started.elapsed().as_millis().max(1) as f64;
                let speed = (content_length as f64) / (ms / 1000.0);
                let _ = self.history.record(TransferHistoryEntry {
                    transfer_id: Uuid::new_v4(),
                    role: TransferRole::Receiver,
                    peer_device_id: self.local_device_id.clone(),
                    peer_name: "Browser Share".into(),
                    items: vec![clean_rel.clone()],
                    total_bytes: content_length as u64,
                    transferred_bytes: content_length as u64,
                    resumed_bytes: 0,
                    average_speed_bytes_per_sec: speed,
                    status: HistoryStatus::Completed,
                    saved_paths: vec![final_path.clone()],
                    error: None,
                    timestamp_unix_ms: Utc::now().timestamp_millis(),
                });
                let notif: AppNotification = self.notifications.push(
                    NotificationKind::TransferCompleted,
                    "Received from Browser",
                    format!("Saved {clean_rel}"),
                );
                let _ = self.events_tx.send(CoreEvent::Notification { notification: notif });
                let resp = serde_json::json!({ "saved": final_path.to_string_lossy() }).to_string();
                write_simple_response(&mut stream, "200 OK", "application/json", resp.as_bytes()).await
            }
            ("POST", "/api/text") => {
                if content_length > 256 * 1024 {
                    return write_simple_response(&mut stream, "413 Payload Too Large", "text/plain", b"Text too large").await;
                }
                let mut body = Vec::with_capacity(content_length);
                let take = body_prefix.len().min(content_length);
                body.extend_from_slice(&body_prefix[..take]);
                let mut remaining = content_length.saturating_sub(take);
                let mut io_buf = [0u8; 4096];
                while remaining > 0 {
                    let max_read = remaining.min(io_buf.len());
                    let n = stream.read(&mut io_buf[..max_read]).await?;
                    if n == 0 {
                        break;
                    }
                    body.extend_from_slice(&io_buf[..n]);
                    remaining -= n;
                }
                let text = String::from_utf8_lossy(&body).to_string();
                if let Err(e) = ClipboardSharing::validate_text(&text) {
                    return write_simple_response(&mut stream, "400 Bad Request", "text/plain", e.as_bytes()).await;
                }
                let entry = self.clipboard.record(
                    Uuid::new_v4(),
                    ClipboardDirection::Received,
                    "text/plain",
                    text,
                    &self.local_device_id,
                    "Browser Share",
                );
                let notif = self.notifications.push(
                    NotificationKind::ClipboardReceived,
                    "Text Received from Browser",
                    entry.text.clone(),
                );
                let _ = self.events_tx.send(CoreEvent::ClipboardReceived { entry });
                let _ = self.events_tx.send(CoreEvent::Notification { notification: notif });
                write_simple_response(&mut stream, "200 OK", "application/json", b"{\"ok\":true}").await
            }
            _ => write_simple_response(&mut stream, "404 Not Found", "text/plain", b"Not found").await,
        }
    }
}

fn collect_browser_items(
    input: &Path,
    out: &mut Vec<BrowserShareItem>,
    total: &mut u64,
) -> Result<(), CoreError> {
    let meta = std::fs::symlink_metadata(input)?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if meta.is_file() {
        let name = input
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| CoreError::InvalidConfig("invalid filename".into()))?;
        let rel = sanitize_relative_path(name)?;
        *total += meta.len();
        out.push(BrowserShareItem {
            relative_path: rel,
            source_path: input.to_path_buf(),
            size_bytes: meta.len(),
        });
    } else if meta.is_dir() {
        let root_name = input.file_name().and_then(|s| s.to_str()).unwrap_or("folder");
        let canon_root = std::fs::canonicalize(input)?;
        for entry in walkdir::WalkDir::new(input).follow_links(false).into_iter().flatten() {
            if entry.file_type().is_symlink() || !entry.file_type().is_file() {
                continue;
            }
            if !std::fs::canonicalize(entry.path())?.starts_with(&canon_root) {
                continue;
            }
            let rel_inside = entry.path().strip_prefix(input).map_err(|e| CoreError::InvalidConfig(e.to_string()))?;
            let rel = sanitize_relative_path(&Path::new(root_name).join(rel_inside).to_string_lossy().replace('\\', "/"))?;
            let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
            *total += sz;
            out.push(BrowserShareItem {
                relative_path: rel,
                source_path: entry.path().to_path_buf(),
                size_bytes: sz,
            });
        }
    }
    Ok(())
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn parse_http_range(hdr: Option<&str>, total: u64) -> (u64, u64, bool) {
    if total == 0 {
        return (0, 0, false);
    }
    let Some(raw) = hdr else {
        return (0, total - 1, false);
    };
    let Some(spec) = raw.strip_prefix("bytes=") else {
        return (0, total - 1, false);
    };
    let first = spec.split(',').next().unwrap_or("").trim();
    let Some((s_str, e_str)) = first.split_once('-') else {
        return (0, total - 1, false);
    };
    let start = s_str.trim().parse::<u64>().unwrap_or(0);
    let end = if e_str.trim().is_empty() {
        total - 1
    } else {
        e_str.trim().parse::<u64>().unwrap_or(total - 1).min(total - 1)
    };
    (start, end, true)
}

async fn write_simple_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(hdr.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

fn portal_html() -> &'static str {
    r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<meta name="theme-color" content="#7A00D1" />
<link rel="icon" type="image/svg+xml" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 150 150'%3E%3Crect x='2' y='2' width='146' height='146' rx='34' fill='%23ffffff' stroke='%23E5D2FB' stroke-width='4'/%3E%3Cg transform='translate(15,15) scale(0.8)'%3E%3Cpath d='M62 6 L87 6 L144 143 L121 143 L103 101 L114 101 L114 87 L100 87 L74.5 24 L49 87 L35 87 L35 101 L46 101 L28 143 L5 143 Z' fill='%237A00D1'/%3E%3Cpath d='M73.5 76.0 Q77.9 84.6 81.6 91.3 Q89.1 92.8 98.7 94.3 Q91.9 101.2 86.6 106.8 Q87.6 114.4 89.1 123.9 Q80.4 119.6 73.5 116.3 Q66.6 119.6 57.9 123.9 Q59.4 114.4 60.4 106.8 Q55.1 101.2 48.3 94.3 Q57.9 92.8 65.4 91.3 Q69.1 84.6 73.5 76.0 Z' fill='%23C788FF'/%3E%3C/g%3E%3C/svg%3E" />
<title>Anything — Browser Share</title>
<style>
  body { margin: 0; font-family: system-ui, -apple-system, sans-serif; background: #FBF9FF; color: #11131B; }
  .wrap { max-width: 680px; margin: 0 auto; padding: 24px 16px 48px; }
  .hero { text-align: center; margin-bottom: 20px; background: radial-gradient(120% 90% at 50% 0%, #EAD9FF 0%, rgba(251,249,255,0) 75%); padding-top: 8px; border-radius: 18px; }
  .logo { width: 52px; height: 52px; display: inline-flex; align-items: center; justify-content: center; margin-bottom: 8px; }
  .card { background: #fff; border: 1px solid rgba(122,0,209,0.12); border-radius: 18px; padding: 18px; margin-bottom: 14px; box-shadow: 0 4px 18px rgba(49,10,89,0.05); }
  .btn { border: 0; border-radius: 11px; padding: 10px 16px; font-weight: 600; cursor: pointer; font-size: 14px; background: linear-gradient(135deg,#9B4DFF,#7A00D1); color: #fff; text-decoration: none; display: inline-block; }
  .btn-sec { background: #F3EBFF; color: #7A00D1; border: 1px solid rgba(122,0,209,0.2); }
  .row { display: flex; justify-content: space-between; align-items: center; gap: 10px; padding: 10px 12px; border-radius: 12px; background: #FBF9FF; border: 1px solid rgba(122,0,209,0.09); margin-top: 8px; }
  input[type=text], textarea { width: 100%; box-sizing: border-box; padding: 10px 12px; border: 1px solid rgba(122,0,209,0.22); border-radius: 10px; font-family: inherit; margin-bottom: 10px; }
  .muted { color: #6B7085; font-size: 13px; }
  progress { width: 100%; height: 8px; border-radius: 8px; margin-top: 8px; accent-color: #7A00D1; }
  footer { text-align: center; margin-top: 18px; font-size: 12px; color: #6B7085; }
</style>
</head>
<body>
<div class="wrap">
  <div class="hero">
    <div class="logo" aria-label="Anything Logo">
      <svg width="52" height="52" viewBox="0 0 150 150" fill="none" xmlns="http://www.w3.org/2000/svg">
        <rect x="2" y="2" width="146" height="146" rx="34" fill="#FFFFFF" stroke="#E5D2FB" stroke-width="4"/>
        <g transform="translate(15,15) scale(0.8)">
          <path d="M62 6 L87 6 L144 143 L121 143 L103 101 L114 101 L114 87 L100 87 L74.5 24 L49 87 L35 87 L35 101 L46 101 L28 143 L5 143 Z" fill="#7A00D1"/>
          <path d="M73.5 76.0 Q77.9 84.6 81.6 91.3 Q89.1 92.8 98.7 94.3 Q91.9 101.2 86.6 106.8 Q87.6 114.4 89.1 123.9 Q80.4 119.6 73.5 116.3 Q66.6 119.6 57.9 123.9 Q59.4 114.4 60.4 106.8 Q55.1 101.2 48.3 94.3 Q57.9 92.8 65.4 91.3 Q69.1 84.6 73.5 76.0 Z" fill="#C788FF"/>
        </g>
      </svg>
    </div>
    <h1 style="margin:0;font-size:22px;">Anything</h1>
    <div id="peerTitle" class="muted">Connecting to session...</div>
  </div>
  <div id="downloadsCard" class="card" style="display:none;">
    <h2 style="margin:0 0 8px;font-size:16px;">Download Files</h2>
    <div id="fileRows"></div>
  </div>
  <div class="card">
    <h2 style="margin:0 0 8px;font-size:16px;">Send Files to Device</h2>
    <input id="fileInput" type="file" multiple style="display:none" />
    <button class="btn" onclick="document.getElementById('fileInput').click()">Choose Files to Send</button>
    <div id="uploadStatus" class="muted" style="margin-top:8px;">Files upload directly over your connection to Downloads/Anything.</div>
    <progress id="uploadBar" value="0" max="100" style="display:none"></progress>
  </div>
  <div class="card">
    <h2 style="margin:0 0 8px;font-size:16px;">Send Quick Text / Link</h2>
    <textarea id="clipBox" rows="2" placeholder="Paste text or link..."></textarea>
    <button class="btn btn-sec" onclick="sendText()">Send Text Snippet</button>
    <span id="clipStatus" class="muted" style="margin-left:8px;"></span>
  </div>
  <footer>Anything v0.1.0 · Created by <strong>Yaswanth.B</strong> · MIT License</footer>
</div>
<script>
const token = new URLSearchParams(location.search).get('token') || '';
function fmtBytes(n){ if(n<1024)return n+' B'; if(n<1048576)return (n/1024).toFixed(1)+' KB'; return (n/1048576).toFixed(1)+' MB'; }
async function init() {
  const res = await fetch('/api/info?token=' + encodeURIComponent(token));
  if (!res.ok) { document.getElementById('peerTitle').textContent = await res.text(); return; }
  const info = await res.json();
  document.getElementById('peerTitle').textContent = 'Connected to ' + info.device_name;
  if (info.items && info.items.length > 0) {
    document.getElementById('downloadsCard').style.display = 'block';
    const root = document.getElementById('fileRows');
    root.innerHTML = '';
    for (const it of info.items) {
      const row = document.createElement('div');
      row.className = 'row';
      const left = document.createElement('div');
      left.innerHTML = '<div style="font-weight:600;font-size:14px;"></div><div class="muted">' + fmtBytes(it.size_bytes) + '</div>';
      left.firstChild.textContent = it.relative_path;
      const a = document.createElement('a');
      a.className = 'btn';
      a.textContent = 'Download';
      a.href = '/api/download?token=' + encodeURIComponent(token) + '&idx=' + it.index;
      row.appendChild(left);
      row.appendChild(a);
      root.appendChild(row);
    }
  }
}
document.getElementById('fileInput').addEventListener('change', async (ev) => {
  const files = Array.from(ev.target.files || []);
  const status = document.getElementById('uploadStatus');
  const bar = document.getElementById('uploadBar');
  if (!files.length) return;
  bar.style.display = 'block';
  for (let i = 0; i < files.length; i++) {
    const f = files[i];
    status.textContent = 'Uploading ' + f.name + ' (' + (i+1) + '/' + files.length + ')...';
    await new Promise((resolve, reject) => {
      const xhr = new XMLHttpRequest();
      xhr.open('POST', '/api/upload?token=' + encodeURIComponent(token) + '&name=' + encodeURIComponent(f.name));
      xhr.upload.onprogress = (e) => { if (e.lengthComputable) bar.value = Math.round((e.loaded / e.total) * 100); };
      xhr.onload = () => xhr.status < 300 ? resolve() : reject(xhr.responseText);
      xhr.onerror = () => reject('Network error');
      xhr.send(f);
    });
  }
  status.textContent = 'Sent ' + files.length + ' file(s) successfully!';
});
async function sendText() {
  const txt = document.getElementById('clipBox').value;
  if (!txt.trim()) return;
  const r = await fetch('/api/text?token=' + encodeURIComponent(token), { method: 'POST', body: txt });
  document.getElementById('clipStatus').textContent = r.ok ? 'Sent!' : await r.text();
  if (r.ok) document.getElementById('clipBox').value = '';
}
init();
</script>
</body>
</html>"##
}
