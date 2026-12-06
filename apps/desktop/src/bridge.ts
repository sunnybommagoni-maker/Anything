import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import type {
  AnythingConfig,
  AppNotification,
  BrowserShareSummary,
  ClipboardEntry,
  ConnectionDiagnostics,
  CoreEvent,
  DeviceRecord,
  DiagnosticsSnapshot,
  FirewallStatus,
  IdentitySummary,
  IncomingTransferRequest,
  Platform,
  QueuedTransfer,
  RemoteShareInfo,
  TransferHistoryEntry,
  TransferPriority,
} from "@anything/shared";

export interface IssuedPairingDto {
  qr_uri: string;
  short_code: string;
  expires_at_unix_ms: number;
  device_id: string;
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export interface AnythingDesktopBridge {
  isNative: boolean;
  getIdentity(): Promise<IdentitySummary>;
  createPairingQr(ttlSecs?: number): Promise<IssuedPairingDto>;
  createRemoteShare(ttlSecs?: number): Promise<RemoteShareInfo>;
  pairWithUri(uri: string): Promise<DeviceRecord>;
  pairWithRemoteCode(codeOrUri: string): Promise<DeviceRecord>;
  createBrowserShareLink(paths: string[], ttlSecs?: number): Promise<BrowserShareSummary>;
  trustDiscoveredDevice(deviceId: string): Promise<DeviceRecord>;
  openFolder(path: string): Promise<void>;
  registerManualPeer(
    deviceId: string,
    displayName: string,
    platform: Platform,
    addr: string
  ): Promise<DeviceRecord>;
  listDevices(): Promise<DeviceRecord[]>;
  refreshDiscovery(): Promise<DeviceRecord[]>;
  updateTrustPermissions(
    deviceId: string,
    autoAcceptTransfers?: boolean,
    allowClipboard?: boolean,
    allowRemoteBrowse?: boolean
  ): Promise<void>;
  revokeTrustedDevice(deviceId: string): Promise<void>;
  forgetDevice(deviceId: string): Promise<void>;
  sendFiles(
    targetDeviceIds: string[],
    paths: string[],
    priority?: TransferPriority
  ): Promise<string[]>;
  acceptIncomingTransfer(transferId: string, saveDirOverride?: string): Promise<void>;
  rejectIncomingTransfer(transferId: string): Promise<void>;
  pauseTransfer(transferId: string): Promise<void>;
  resumeOrRetryTransfer(transferId: string): Promise<void>;
  cancelTransfer(transferId: string): Promise<void>;
  listTransfers(): Promise<QueuedTransfer[]>;
  listIncomingRequests(): Promise<IncomingTransferRequest[]>;
  listHistory(): Promise<TransferHistoryEntry[]>;
  clearHistory(): Promise<void>;
  sendClipboard(targetDeviceId: string, text: string): Promise<ClipboardEntry>;
  listClipboard(): Promise<ClipboardEntry[]>;
  pingDevice(targetDeviceId: string): Promise<ConnectionDiagnostics>;
  listNotifications(): Promise<AppNotification[]>;
  getConfig(): Promise<AnythingConfig>;
  updateConfig(updated: AnythingConfig): Promise<AnythingConfig>;
  diagnostics(): Promise<DiagnosticsSnapshot>;
  checkWindowsFirewall(): Promise<FirewallStatus>;
  allowWindowsFirewall(): Promise<FirewallStatus>;
  testRemoteServers(relayUrl?: string | null, signalingUrl?: string | null): Promise<string>;
  pickFiles(): Promise<string[]>;
  pickFolder(): Promise<string[]>;
  pickSaveFolder(): Promise<string | null>;
  subscribe(
    onEvent: (ev: CoreEvent) => void,
    onFilesDropped: (paths: string[]) => void
  ): Promise<() => void>;
}

export function createDesktopBridge(): AnythingDesktopBridge {
  if (isTauriRuntime()) {
    return {
      isNative: true,
      getIdentity: () => invoke("get_identity"),
      createPairingQr: (ttlSecs) => invoke("create_pairing_qr", { ttlSecs }),
      createRemoteShare: (ttlSecs) => invoke("create_remote_share", { ttlSecs }),
      pairWithUri: (uri) => invoke("pair_with_uri", { uri }),
      pairWithRemoteCode: (codeOrUri) => invoke("pair_with_remote_code", { codeOrUri }),
      createBrowserShareLink: (paths, ttlSecs) =>
        invoke("create_browser_share_link", { paths, ttlSecs }),
      trustDiscoveredDevice: (deviceId) => invoke("trust_discovered_device", { deviceId }),
      openFolder: (path) => invoke("open_folder", { path }),
      registerManualPeer: (deviceId, displayName, platform, addr) =>
        invoke("register_manual_peer", { deviceId, displayName, platform, addr }),
      listDevices: () => invoke("list_devices"),
      refreshDiscovery: () => invoke("refresh_discovery"),
      updateTrustPermissions: (deviceId, autoAcceptTransfers, allowClipboard, allowRemoteBrowse) =>
        invoke("update_device_trust_permissions", {
          deviceId,
          autoAcceptTransfers,
          allowClipboard,
          allowRemoteBrowse,
        }),
      revokeTrustedDevice: (deviceId) => invoke("revoke_trusted_device", { deviceId }),
      forgetDevice: (deviceId) => invoke("forget_device", { deviceId }),
      sendFiles: (targetDeviceIds, paths, priority) =>
        invoke("send_files", { targetDeviceIds, paths, priority }),
      acceptIncomingTransfer: (transferId, saveDirOverride) =>
        invoke("accept_incoming_transfer", { transferId, saveDirOverride }),
      rejectIncomingTransfer: (transferId) =>
        invoke("reject_incoming_transfer", { transferId }),
      pauseTransfer: (transferId) => invoke("pause_transfer", { transferId }),
      resumeOrRetryTransfer: (transferId) =>
        invoke("resume_or_retry_transfer", { transferId }),
      cancelTransfer: (transferId) => invoke("cancel_transfer", { transferId }),
      listTransfers: () => invoke("list_transfers"),
      listIncomingRequests: () => invoke("list_incoming_requests"),
      listHistory: () => invoke("list_history"),
      clearHistory: () => invoke("clear_history"),
      sendClipboard: (targetDeviceId, text) =>
        invoke("send_clipboard", { targetDeviceId, text }),
      listClipboard: () => invoke("list_clipboard"),
      pingDevice: (targetDeviceId) => invoke("ping_device", { targetDeviceId }),
      listNotifications: () => invoke("list_notifications"),
      getConfig: () => invoke("get_config"),
      updateConfig: (updated) => invoke("update_config", { updated }),
      diagnostics: () => invoke("diagnostics"),
      checkWindowsFirewall: () => invoke("check_windows_firewall"),
      allowWindowsFirewall: () => invoke("allow_windows_firewall"),
      testRemoteServers: (relayUrl, signalingUrl) =>
        invoke("test_remote_servers", { relayUrl: relayUrl ?? null, signalingUrl: signalingUrl ?? null }),
      pickFiles: async () => {
        const res = await openDialog({ multiple: true, directory: false });
        if (!res) return [];
        return Array.isArray(res) ? res : [res];
      },
      pickFolder: async () => {
        const res = await openDialog({ multiple: true, directory: true });
        if (!res) return [];
        return Array.isArray(res) ? res : [res];
      },
      pickSaveFolder: async () => {
        const res = await openDialog({ multiple: false, directory: true });
        if (!res) return null;
        return Array.isArray(res) ? res[0] ?? null : res;
      },
      subscribe: async (onEvent, onFilesDropped) => {
        const unlistenCore = await listen<CoreEvent>("anything://core-event", (e) => {
          onEvent(e.payload);
        });
        const unlistenDrop = await listen<string[]>("anything://files-dropped", (e) => {
          onFilesDropped(e.payload);
        });
        return () => {
          unlistenCore();
          unlistenDrop();
        };
      },
    };
  }

  // Non-Tauri browser preview bridge (explicitly marked `isNative: false` — never fakes transfers).
  const previewConfig: AnythingConfig = {
    data_dir: "Local AppData (requires Tauri desktop runtime)",
    device_name: "Anything Preview",
    download_dir: "Downloads/Anything",
    listen_port: 48720,
    udp_discovery_port: 48721,
    enable_mdns: true,
    enable_udp_beacon: true,
    enable_web_portal: true,
    web_portal_port: 48724,
    enable_upnp: true,
    host_personal_relay: false,
    relay_url: null,
    signaling_url: null,
    auto_accept_trusted: false,
    allow_clipboard_from_trusted: false,
    remote_browse_enabled: false,
    conflict_policy: "rename",
    chunk_size: 524288,
    max_concurrent_transfers: 3,
    notifications_enabled: true,
    start_on_boot: false,
    theme: "system",
    session_scope: null,
  };

  return {
    isNative: false,
    getIdentity: async () => ({
      device_id: "preview-runtime-inactive",
      display_name: previewConfig.device_name,
      platform: "windows",
      fingerprint_hex: "0".repeat(64),
      fingerprint_short: "PREVIEW-ONLY-MODE",
      listen_port: 48720,
      local_addrs: ["127.0.0.1:48720"],
      wan_ip: null,
      upnp_mapped: false,
      firewall_allowed: true,
      personal_relay_url: null,
      personal_signaling_url: null,
    }),
    createPairingQr: async () => ({
      qr_uri: "anything://pair?v=1&id=preview&name=AnythingPreview&plat=windows&fp=0000&addrs=127.0.0.1:48720&tid=preview&sec=cHJldmlldw&code=ANY-0000-PRVW&exp=1999999999999",
      short_code: "ANY-0000-PRVW",
      expires_at_unix_ms: Date.now() + 300_000,
      device_id: "preview-runtime-inactive",
    }),
    createRemoteShare: async () => ({
      qr_uri: "anything://pair?v=1&id=preview&name=AnythingPreview&plat=windows&fp=0000&addrs=127.0.0.1:48720&tid=preview&sec=cHJldmlldw&code=ANY-0000-PRVW&exp=1999999999999",
      short_code: "ANY-0000-PRVW",
      expires_at_unix_ms: Date.now() + 300_000,
      registered_with_signaling: false,
      has_relay: false,
      device_id: "preview-runtime-inactive",
    }),
    pairWithUri: async () => {
      throw new Error("Launch via Tauri desktop runtime (`anything-desktop`) for live encrypted transfers.");
    },
    pairWithRemoteCode: async () => {
      throw new Error("Launch via Tauri desktop runtime (`anything-desktop`) to connect via code.");
    },
    createBrowserShareLink: async () => {
      throw new Error("Launch via Tauri desktop runtime (`anything-desktop`) for browser share links.");
    },
    trustDiscoveredDevice: async () => {
      throw new Error("Launch via Tauri desktop runtime (`anything-desktop`) to trust peers.");
    },
    openFolder: async () => {},
    registerManualPeer: async (deviceId, displayName, platform, addr) => ({
      device_id: deviceId,
      display_name: displayName,
      platform,
      fingerprint_short: "MANUAL-PREVIEW",
      capabilities: {
        direct_tcp: true,
        encrypted_aead: true,
        chunk_resume: true,
        folder_transfer: true,
        clipboard_share: true,
        webrtc: false,
        relay: true,
      },
      status: "discovered",
      trusted: false,
      auto_accept_transfers: false,
      allow_clipboard: false,
      allow_remote_browse: false,
      endpoints: [{ addr, source: "manual", last_seen_unix_ms: Date.now() }],
      last_seen_unix_ms: Date.now(),
    }),
    listDevices: async () => [],
    refreshDiscovery: async () => [],
    updateTrustPermissions: async () => {},
    revokeTrustedDevice: async () => {},
    forgetDevice: async () => {},
    sendFiles: async () => {
      throw new Error("Native file transfer requires the Tauri desktop runtime or Web Receiver.");
    },
    acceptIncomingTransfer: async () => {},
    rejectIncomingTransfer: async () => {},
    pauseTransfer: async () => {},
    resumeOrRetryTransfer: async () => {},
    cancelTransfer: async () => {},
    listTransfers: async () => [],
    listIncomingRequests: async () => [],
    listHistory: async () => [],
    clearHistory: async () => {},
    sendClipboard: async () => {
      throw new Error("Clipboard sync requires the Tauri desktop runtime.");
    },
    listClipboard: async () => [],
    pingDevice: async () => {
      throw new Error("Diagnostics ping requires the Tauri desktop runtime.");
    },
    listNotifications: async () => [],
    getConfig: async () => previewConfig,
    updateConfig: async (u) => u,
    diagnostics: async () => ({
      app_version: "0.1.0",
      device_id: "preview-runtime-inactive",
      fingerprint_short: "PREVIEW-ONLY-MODE",
      listen_addr: "unavailable in browser preview",
      uptime_secs: 0,
      interfaces: { interfaces: [] },
      recent_connections: [],
      discovery_notices: ["Running outside Tauri desktop container."],
      pending_recovery_count: 0,
      active_transfer_count: 0,
    }),
    checkWindowsFirewall: async () => ({
      supported: false,
      allowed: true,
      exe_path: "",
      details: "Preview mode",
    }),
    allowWindowsFirewall: async () => ({
      supported: false,
      allowed: true,
      exe_path: "",
      details: "Preview mode",
    }),
    testRemoteServers: async () => "Preview mode: launch desktop app to test remote servers.",
    pickFiles: async () => [],
    pickFolder: async () => [],
    pickSaveFolder: async () => null,
    subscribe: async () => () => {},
  };
}
