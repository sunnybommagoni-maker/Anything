import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, fireEvent, waitFor } from "@testing-library/react";
import "@testing-library/jest-dom/vitest";
import { App } from "./App";
import type { AnythingDesktopBridge } from "./bridge";

afterEach(cleanup);

function mockBridge(): AnythingDesktopBridge {
  return {
    isNative: true,
    getIdentity: vi.fn().mockResolvedValue({
      device_id: "dev-local",
      display_name: "My Laptop",
      platform: "windows",
      fingerprint_hex: "aa".repeat(32),
      fingerprint_short: "AAAA-BBBB-CCCC-DDDD",
      listen_port: 48720,
      web_portal_port: 48724,
      local_addrs: ["192.168.1.10:48720"],
    }),
    createPairingQr: vi.fn().mockResolvedValue({
      qr_uri: "anything://pair?v=1&id=dev-local&fp=aa&addrs=192.168.1.10:48720&tid=t1&sec=c2Vj&exp=1999999999999",
      short_code: "ANY-1234-5678",
      expires_at_unix_ms: Date.now() + 300_000,
      device_id: "dev-local",
    }),
    createRemoteShare: vi.fn().mockResolvedValue({
      qr_uri: "anything://pair?v=1&id=dev-local&fp=aa&addrs=192.168.1.10:48720&tid=t1&sec=c2Vj&exp=1999999999999",
      short_code: "ANY-1234-5678",
      expires_at_unix_ms: Date.now() + 300_000,
      registered_with_signaling: false,
      has_relay: false,
      device_id: "dev-local",
    }),
    pairWithUri: vi.fn(),
    pairWithRemoteCode: vi.fn(),
    createBrowserShareLink: vi.fn().mockResolvedValue({
      token: "tok1",
      urls: ["http://192.168.1.10:48724/?token=tok1"],
      mode: "receive",
      items: [],
      total_bytes: 0,
      expires_at_unix_ms: Date.now() + 300_000,
    }),
    trustDiscoveredDevice: vi.fn(),
    openFolder: vi.fn(),
    registerManualPeer: vi.fn(),
    listDevices: vi.fn().mockResolvedValue([]),
    refreshDiscovery: vi.fn().mockResolvedValue([]),
    updateTrustPermissions: vi.fn(),
    revokeTrustedDevice: vi.fn(),
    forgetDevice: vi.fn(),
    sendFiles: vi.fn(),
    acceptIncomingTransfer: vi.fn(),
    rejectIncomingTransfer: vi.fn(),
    pauseTransfer: vi.fn(),
    resumeOrRetryTransfer: vi.fn(),
    cancelTransfer: vi.fn(),
    listTransfers: vi.fn().mockResolvedValue([]),
    listIncomingRequests: vi.fn().mockResolvedValue([]),
    listHistory: vi.fn().mockResolvedValue([]),
    clearHistory: vi.fn(),
    sendClipboard: vi.fn(),
    listClipboard: vi.fn().mockResolvedValue([]),
    pingDevice: vi.fn(),
    listNotifications: vi.fn().mockResolvedValue([]),
    getConfig: vi.fn().mockResolvedValue({
      data_dir: "C:\\Users\\test\\AppData\\Anything",
      device_name: "My Laptop",
      download_dir: "C:\\Users\\test\\Downloads\\Anything",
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
      theme: "light",
      session_scope: null,
    }),
    updateConfig: vi.fn().mockImplementation(async (u) => u),
    diagnostics: vi.fn().mockResolvedValue({
      app_version: "0.1.0",
      device_id: "dev-local",
      fingerprint_short: "AAAA-BBBB-CCCC-DDDD",
      listen_addr: "0.0.0.0:48720",
      uptime_secs: 10,
      interfaces: { interfaces: [] },
      recent_connections: [],
      discovery_notices: [],
      pending_recovery_count: 0,
      active_transfer_count: 0,
    }),
    checkWindowsFirewall: vi.fn().mockResolvedValue({
      supported: true,
      allowed: true,
      exe_path: "C:\\Anything\\anything-desktop.exe",
      details: "Allowed",
    }),
    allowWindowsFirewall: vi.fn().mockResolvedValue({
      supported: true,
      allowed: true,
      exe_path: "C:\\Anything\\anything-desktop.exe",
      details: "Allowed",
    }),
    testRemoteServers: vi.fn().mockResolvedValue("Reachable"),
    pickFiles: vi.fn().mockResolvedValue([]),
    pickFolder: vi.fn().mockResolvedValue([]),
    pickSaveFolder: vi.fn().mockResolvedValue(null),
    subscribe: vi.fn().mockResolvedValue(() => {}),
  };
}

describe("Desktop App", () => {
  it("renders lavender home screen, opens Receive QR modal, and navigates Settings", async () => {
    const bridge = mockBridge();
    render(<App bridge={bridge} />);

    await waitFor(() => {
      expect(screen.getByText("My Laptop")).toBeInTheDocument();
      expect(screen.getByText("This device")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: /Receive/i }));
    await waitFor(() => {
      expect(screen.getByText("ANY-1234-5678")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByLabelText("Close modal"));
    fireEvent.click(screen.getByText("Settings"));
    expect(screen.getByText("Identity & Storage")).toBeInTheDocument();
  });
});
