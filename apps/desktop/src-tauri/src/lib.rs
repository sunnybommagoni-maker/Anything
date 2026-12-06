use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::{DragDropEvent, Emitter, State, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use uuid::Uuid;

use anything_core::{
    allow_windows_firewall as core_allow_fw, check_windows_firewall as core_check_fw,
    AnythingConfig, AnythingNode, AppNotification, BrowserShareSummary, ClipboardEntry, CoreEvent,
    DiagnosticsSnapshot, FileSystemAdapter, FirewallStatus, IdentitySummary,
    IncomingTransferRequest, RemoteShareInfo, TransferHistoryEntry,
};
use anything_device::DeviceRecord;
use anything_protocol::Platform;
use anything_security::TrustedDevice;
use anything_transfer::{QueuedTransfer, TransferPriority};
use anything_transport::ConnectionDiagnostics;

struct AppState {
    node: Arc<AnythingNode>,
}

#[derive(Debug, Clone, Serialize)]
struct IssuedPairingDto {
    qr_uri: String,
    short_code: String,
    expires_at_unix_ms: i64,
    device_id: String,
}

#[tauri::command]
fn get_identity(state: State<'_, AppState>) -> IdentitySummary {
    state.node.identity_summary()
}

#[tauri::command]
fn create_pairing_qr(state: State<'_, AppState>, ttl_secs: Option<i64>) -> Result<IssuedPairingDto, String> {
    let issued = state
        .node
        .create_pairing_qr(ttl_secs.unwrap_or(300))
        .map_err(|e| e.to_string())?;
    Ok(IssuedPairingDto {
        qr_uri: issued.qr_uri,
        short_code: issued.payload.short_code,
        expires_at_unix_ms: issued.payload.expires_at_unix_ms,
        device_id: issued.payload.device_id,
    })
}

#[tauri::command]
async fn create_remote_share(
    state: State<'_, AppState>,
    ttl_secs: Option<i64>,
) -> Result<RemoteShareInfo, String> {
    state
        .node
        .create_remote_share(ttl_secs.unwrap_or(300))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pair_with_remote_code(
    state: State<'_, AppState>,
    code_or_uri: String,
) -> Result<DeviceRecord, String> {
    state
        .node
        .pair_with_remote_code(&code_or_uri)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_browser_share_link(
    state: State<'_, AppState>,
    paths: Vec<String>,
    ttl_secs: Option<i64>,
) -> Result<BrowserShareSummary, String> {
    let pb: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    state
        .node
        .create_browser_share_link(pb, ttl_secs.unwrap_or(1800))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn trust_discovered_device(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<DeviceRecord, String> {
    state
        .node
        .trust_discovered_device(&device_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    let target = PathBuf::from(&path);
    let dir = if target.is_file() {
        target.parent().unwrap_or(&target).to_path_buf()
    } else {
        target
    };
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn pair_with_uri(state: State<'_, AppState>, uri: String) -> Result<DeviceRecord, String> {
    state.node.pair_with_uri(&uri).map_err(|e| e.to_string())
}

#[tauri::command]
fn register_manual_peer(
    state: State<'_, AppState>,
    device_id: String,
    display_name: String,
    platform: String,
    addr: String,
) -> DeviceRecord {
    state.node.register_manual_peer(
        device_id,
        display_name,
        Platform::from_str_lossy(&platform),
        addr,
    )
}

#[tauri::command]
fn list_devices(state: State<'_, AppState>) -> Vec<DeviceRecord> {
    state.node.list_devices()
}

#[tauri::command]
async fn refresh_discovery(state: State<'_, AppState>) -> Result<Vec<DeviceRecord>, String> {
    state
        .node
        .refresh_discovery()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_trusted_devices(state: State<'_, AppState>) -> Vec<TrustedDevice> {
    state.node.list_trusted_devices()
}

#[tauri::command]
fn update_device_trust_permissions(
    state: State<'_, AppState>,
    device_id: String,
    auto_accept_transfers: Option<bool>,
    allow_clipboard: Option<bool>,
    allow_remote_browse: Option<bool>,
) -> Result<Option<TrustedDevice>, String> {
    state
        .node
        .update_device_trust_permissions(
            &device_id,
            auto_accept_transfers,
            allow_clipboard,
            allow_remote_browse,
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn revoke_trusted_device(state: State<'_, AppState>, device_id: String) -> Result<bool, String> {
    state
        .node
        .revoke_trusted_device(&device_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn forget_device(state: State<'_, AppState>, device_id: String) -> bool {
    state.node.forget_device(&device_id)
}

#[tauri::command]
async fn send_files(
    state: State<'_, AppState>,
    target_device_ids: Vec<String>,
    paths: Vec<String>,
    priority: Option<TransferPriority>,
) -> Result<Vec<String>, String> {
    let pb: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let ids = state
        .node
        .send_files(target_device_ids, pb, priority.unwrap_or_default())
        .await
        .map_err(|e| e.to_string())?;
    Ok(ids.into_iter().map(|id| id.to_string()).collect())
}

#[tauri::command]
fn accept_incoming_transfer(
    state: State<'_, AppState>,
    transfer_id: String,
    save_dir_override: Option<String>,
) -> Result<(), String> {
    let id = Uuid::parse_str(&transfer_id).map_err(|e| e.to_string())?;
    state
        .node
        .accept_incoming_transfer(id, save_dir_override.map(PathBuf::from))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn reject_incoming_transfer(state: State<'_, AppState>, transfer_id: String) -> Result<(), String> {
    let id = Uuid::parse_str(&transfer_id).map_err(|e| e.to_string())?;
    state
        .node
        .reject_incoming_transfer(id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn pause_transfer(state: State<'_, AppState>, transfer_id: String) -> Result<bool, String> {
    let id = Uuid::parse_str(&transfer_id).map_err(|e| e.to_string())?;
    Ok(state.node.pause_transfer(id))
}

#[tauri::command]
async fn resume_or_retry_transfer(
    state: State<'_, AppState>,
    transfer_id: String,
) -> Result<(), String> {
    let id = Uuid::parse_str(&transfer_id).map_err(|e| e.to_string())?;
    state
        .node
        .resume_or_retry_transfer(id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_transfer(
    state: State<'_, AppState>,
    transfer_id: String,
    reason: Option<String>,
) -> Result<bool, String> {
    let id = Uuid::parse_str(&transfer_id).map_err(|e| e.to_string())?;
    Ok(state
        .node
        .cancel_transfer(id, reason.as_deref().unwrap_or("canceled by user")))
}

#[tauri::command]
fn list_transfers(state: State<'_, AppState>) -> Vec<QueuedTransfer> {
    state.node.list_transfers()
}

#[tauri::command]
fn list_incoming_requests(state: State<'_, AppState>) -> Vec<IncomingTransferRequest> {
    state.node.list_incoming_requests()
}

#[tauri::command]
fn list_history(state: State<'_, AppState>) -> Vec<TransferHistoryEntry> {
    state.node.list_history()
}

#[tauri::command]
fn clear_history(state: State<'_, AppState>) -> Result<(), String> {
    state.node.clear_history().map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_clipboard(
    state: State<'_, AppState>,
    target_device_id: String,
    text: String,
) -> Result<ClipboardEntry, String> {
    state
        .node
        .send_clipboard(&target_device_id, text)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_clipboard(state: State<'_, AppState>) -> Vec<ClipboardEntry> {
    state.node.list_clipboard()
}

#[tauri::command]
async fn ping_device(
    state: State<'_, AppState>,
    target_device_id: String,
) -> Result<ConnectionDiagnostics, String> {
    state
        .node
        .ping_device(&target_device_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_notifications(state: State<'_, AppState>) -> Vec<AppNotification> {
    state.node.list_notifications()
}

#[tauri::command]
fn get_config(state: State<'_, AppState>) -> AnythingConfig {
    state.node.get_config()
}

#[tauri::command]
async fn update_config(
    state: State<'_, AppState>,
    updated: AnythingConfig,
) -> Result<AnythingConfig, String> {
    state
        .node
        .update_config(updated)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn diagnostics(state: State<'_, AppState>) -> DiagnosticsSnapshot {
    state.node.diagnostics()
}

#[tauri::command]
fn check_windows_firewall() -> FirewallStatus {
    core_check_fw()
}

#[tauri::command]
async fn allow_windows_firewall() -> Result<FirewallStatus, String> {
    tokio::task::spawn_blocking(core_allow_fw)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_remote_servers(
    state: State<'_, AppState>,
    relay_url: Option<String>,
    signaling_url: Option<String>,
) -> Result<String, String> {
    state
        .node
        .test_remote_servers(relay_url, signaling_url)
        .await
        .map_err(|e| e.to_string())
}

pub fn run() {
    let _ = tracing_subscriber::fmt().with_env_filter("info").try_init();

    let data_dir = std::env::var("ANYTHING_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| FileSystemAdapter::default_data_dir());
    let cfg = AnythingConfig::load_or_create(&data_dir)
        .unwrap_or_else(|_| AnythingConfig::default_for_data_dir(&data_dir));
    let node = AnythingNode::new(cfg).expect("failed to initialize Anything core node");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(AppState {
            node: Arc::clone(&node),
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let node_start = Arc::clone(&node);
            tauri::async_runtime::spawn(async move {
                // Subscribe before start() so initial discovery & port-reassignment notices aren't missed.
                let mut rx = node_start.subscribe_events();
                if let Err(err) = node_start.start().await {
                    tracing::error!("Failed to start Anything node: {err}");
                }
                while let Ok(ev) = rx.recv().await {
                    let _ = handle.emit("anything://core-event", &ev);
                    if let CoreEvent::Notification { notification } = &ev {
                        if node_start.get_config().notifications_enabled {
                            let _ = handle
                                .notification()
                                .builder()
                                .title(&notification.title)
                                .body(&notification.body)
                                .show();
                        }
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                let path_strs: Vec<String> = paths
                    .iter()
                    .map(|p| p.to_string_lossy().to_string())
                    .collect();
                let _ = window.emit("anything://files-dropped", path_strs);
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_identity,
            create_pairing_qr,
            create_remote_share,
            pair_with_uri,
            pair_with_remote_code,
            create_browser_share_link,
            trust_discovered_device,
            open_folder,
            register_manual_peer,
            list_devices,
            refresh_discovery,
            list_trusted_devices,
            update_device_trust_permissions,
            revoke_trusted_device,
            forget_device,
            send_files,
            accept_incoming_transfer,
            reject_incoming_transfer,
            pause_transfer,
            resume_or_retry_transfer,
            cancel_transfer,
            list_transfers,
            list_incoming_requests,
            list_history,
            clear_history,
            send_clipboard,
            list_clipboard,
            ping_device,
            list_notifications,
            get_config,
            update_config,
            diagnostics,
            check_windows_firewall,
            allow_windows_firewall,
            test_remote_servers,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Anything Tauri desktop application");
}
