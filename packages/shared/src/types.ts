export type Platform =
  | "windows"
  | "android"
  | "linux"
  | "macos"
  | "ios"
  | "web"
  | "unknown";

export type DeviceStatus =
  | "offline"
  | "discovered"
  | "connecting"
  | "connected"
  | "stale";

export type EndpointSource =
  | "mdns"
  | "udp_beacon"
  | "qr_pairing"
  | "manual"
  | "relay";

export interface EndpointCandidate {
  addr: string;
  source: EndpointSource;
  last_seen_unix_ms: number;
}

export interface DeviceCapabilities {
  direct_tcp: boolean;
  encrypted_aead: boolean;
  chunk_resume: boolean;
  folder_transfer: boolean;
  clipboard_share: boolean;
  webrtc: boolean;
  relay: boolean;
}

export interface DeviceRecord {
  device_id: string;
  display_name: string;
  platform: Platform;
  fingerprint_short: string;
  fingerprint_hex?: string | null;
  capabilities: DeviceCapabilities;
  status: DeviceStatus;
  trusted: boolean;
  auto_accept_transfers: boolean;
  allow_clipboard: boolean;
  allow_remote_browse: boolean;
  endpoints: EndpointCandidate[];
  relay_url?: string | null;
  last_seen_unix_ms: number;
  last_connected_unix_ms?: number | null;
  rtt_ms?: number | null;
}

export interface FirewallStatus {
  supported: boolean;
  allowed: boolean;
  exe_path: string;
  details: string;
}

export interface IdentitySummary {
  device_id: string;
  display_name: string;
  platform: Platform;
  fingerprint_hex: string;
  fingerprint_short: string;
  listen_port: number;
  web_portal_port?: number | null;
  local_addrs: string[];
  wan_ip?: string | null;
  upnp_mapped?: boolean;
  firewall_allowed?: boolean;
  personal_relay_url?: string | null;
  personal_signaling_url?: string | null;
}

export interface RemoteShareInfo {
  qr_uri: string;
  short_code: string;
  expires_at_unix_ms: number;
  registered_with_signaling: boolean;
  has_relay: boolean;
  device_id: string;
}

export interface BrowserShareFileInfo {
  index: number;
  relative_path: string;
  size_bytes: number;
}

export interface BrowserShareSummary {
  token: string;
  urls: string[];
  mode: string;
  items: BrowserShareFileInfo[];
  total_bytes: number;
  expires_at_unix_ms: number;
}

export interface PairingPayload {
  protocol_version: number;
  device_id: string;
  display_name: string;
  platform: Platform;
  fingerprint_hex: string;
  addrs: string[];
  relay_url?: string | null;
  token_id: string;
  pairing_secret_b64: string;
  short_code: string;
  expires_at_unix_ms: number;
}

export interface IssuedPairing {
  payload: PairingPayload;
  qr_uri: string;
}

export type TransferRole = "sender" | "receiver";
export type TransferPriority = "high" | "normal" | "low";
export type TransferState =
  | "queued"
  | "awaiting_acceptance"
  | "active"
  | "paused"
  | "completed"
  | "failed"
  | "canceled"
  | "rejected";

export type ConflictPolicy = "rename" | "overwrite" | "skip";
export type ThemePreference = "system" | "light" | "dark";

export interface TransferItemMeta {
  item_index: number;
  relative_path: string;
  size_bytes: number;
  chunk_size: number;
  chunk_count: number;
  blake3_hex: string;
  mime_type: string;
  modified_unix_ms: number;
}

export interface QueuedTransfer {
  transfer_id: string;
  role: TransferRole;
  peer_device_id: string;
  peer_name: string;
  priority: TransferPriority;
  state: TransferState;
  item_names: string[];
  file_count: number;
  total_bytes: number;
  transferred_bytes: number;
  speed_bytes_per_sec: number;
  eta_seconds?: number | null;
  resumed_from_bytes: number;
  error?: string | null;
  created_unix_ms: number;
  updated_unix_ms: number;
}

export interface IncomingTransferRequest {
  transfer_id: string;
  sender_device_id: string;
  sender_name: string;
  sender_platform: Platform;
  sender_fingerprint_short: string;
  sas_code: string;
  items: TransferItemMeta[];
  total_bytes: number;
  received_unix_ms: number;
}

export type HistoryStatus = "completed" | "failed" | "canceled" | "rejected";

export interface TransferHistoryEntry {
  transfer_id: string;
  role: TransferRole;
  peer_device_id: string;
  peer_name: string;
  items: string[];
  total_bytes: number;
  transferred_bytes: number;
  resumed_bytes: number;
  average_speed_bytes_per_sec: number;
  status: HistoryStatus;
  saved_paths: string[];
  error?: string | null;
  timestamp_unix_ms: number;
}

export interface ClipboardEntry {
  clip_id: string;
  direction: "sent" | "received";
  content_type: string;
  text: string;
  peer_device_id: string;
  peer_name: string;
  timestamp_unix_ms: number;
}

export type NotificationKind =
  | "incoming_transfer"
  | "transfer_completed"
  | "transfer_failed"
  | "device_paired"
  | "clipboard_received"
  | "warning";

export interface AppNotification {
  id: string;
  kind: NotificationKind;
  title: string;
  body: string;
  timestamp_unix_ms: number;
  read: boolean;
}

export type ConnectionTier =
  | "direct_lan"
  | "direct_peer_to_peer"
  | "nat_traversal_p2p"
  | "turn_relay";

export interface CandidateAttemptLog {
  tier: ConnectionTier;
  target: string;
  succeeded: boolean;
  latency_ms: number;
  error?: string | null;
}

export interface ConnectionDiagnostics {
  peer_device_id: string;
  active_tier: ConnectionTier;
  active_target: string;
  rtt_ms: number;
  attempts: CandidateAttemptLog[];
}

export interface InterfaceInfo {
  name: string;
  ip: string;
  is_loopback: boolean;
  is_private: boolean;
}

export interface DiagnosticsSnapshot {
  app_version: string;
  device_id: string;
  fingerprint_short: string;
  listen_addr: string;
  uptime_secs: number;
  interfaces: { interfaces: InterfaceInfo[] };
  recent_connections: ConnectionDiagnostics[];
  discovery_notices: string[];
  pending_recovery_count: number;
  active_transfer_count: number;
}

export interface AnythingConfig {
  data_dir: string;
  device_name: string;
  download_dir: string;
  listen_port: number;
  udp_discovery_port: number;
  enable_mdns: boolean;
  enable_udp_beacon: boolean;
  enable_web_portal: boolean;
  web_portal_port: number;
  enable_upnp?: boolean;
  host_personal_relay?: boolean;
  relay_url?: string | null;
  signaling_url?: string | null;
  auto_accept_trusted: boolean;
  allow_clipboard_from_trusted: boolean;
  remote_browse_enabled: boolean;
  conflict_policy: ConflictPolicy;
  chunk_size: number;
  max_concurrent_transfers: number;
  notifications_enabled: boolean;
  start_on_boot: boolean;
  theme: ThemePreference;
  session_scope?: string | null;
}

export type CoreEvent =
  | { type: "device_updated"; device: DeviceRecord }
  | { type: "device_lost"; device_id: string }
  | { type: "incoming_transfer"; request: IncomingTransferRequest }
  | { type: "transfer_updated"; transfer: QueuedTransfer }
  | { type: "clipboard_received"; entry: ClipboardEntry }
  | { type: "notification"; notification: AppNotification }
  | { type: "diagnostics_updated"; diagnostics: ConnectionDiagnostics };
