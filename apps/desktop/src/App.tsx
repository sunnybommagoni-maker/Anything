import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  ArrowDownToLine,
  ArrowRight,
  ArrowRightLeft,
  ArrowUpFromLine,
  Bell,
  Check,
  Clipboard,
  Copy,
  FolderOpen,
  Globe,
  History,
  Home,
  Laptop,
  Link2,
  Moon,
  QrCode,
  Radio,
  RefreshCw,
  Send,
  Settings,
  ShieldCheck,
  Sun,
} from "lucide-react";
import {
  AnythingConfig,
  AppNotification,
  BrowserShareSummary,
  ClipboardEntry,
  ConnectionDiagnostics,
  DeviceRecord,
  DiagnosticsSnapshot,
  formatBytes,
  formatSpeed,
  formatTimestamp,
  IdentitySummary,
  IncomingTransferRequest,
  Platform,
  platformLabel,
  QueuedTransfer,
  RemoteShareInfo,
  ThemePreference,
  TransferHistoryEntry,
  TransferPriority,
} from "@anything/shared";
import {
  AnythingLogo,
  Button,
  Card,
  DeviceCard,
  DropZone,
  FileList,
  Modal,
  NotificationToast,
  PlatformIcon,
  QrCodeDisplay,
  SettingRow,
  SettingsPanel,
  ToggleSwitch,
  TransferQueuePanel,
} from "@anything/ui";
import type { AnythingDesktopBridge } from "./bridge";

type NavTab = "home" | "transfers" | "devices" | "history" | "settings";

export const App: React.FC<{ bridge: AnythingDesktopBridge }> = ({ bridge }) => {
  const [tab, setTab] = useState<NavTab>("home");
  const [identity, setIdentity] = useState<IdentitySummary | null>(null);
  const [devices, setDevices] = useState<DeviceRecord[]>([]);
  const [transfers, setTransfers] = useState<QueuedTransfer[]>([]);
  const [incoming, setIncoming] = useState<IncomingTransferRequest[]>([]);
  const [history, setHistory] = useState<TransferHistoryEntry[]>([]);
  const [clipboardItems, setClipboardItems] = useState<ClipboardEntry[]>([]);
  const [notifications, setNotifications] = useState<AppNotification[]>([]);
  const [config, setConfig] = useState<AnythingConfig | null>(null);
  const [settingsDraft, setSettingsDraft] = useState<AnythingConfig | null>(null);
  const [diagnostics, setDiagnostics] = useState<DiagnosticsSnapshot | null>(null);

  const [stagedPaths, setStagedPaths] = useState<string[]>([]);
  const [selectedRecipientIds, setSelectedRecipientIds] = useState<string[]>([]);
  const [priority, setPriority] = useState<TransferPriority>("normal");
  const [dropActive, setDropActive] = useState(false);

  const [sendModalOpen, setSendModalOpen] = useState(false);
  const [receiveModalOpen, setReceiveModalOpen] = useState(false);
  const [connectModalOpen, setConnectModalOpen] = useState(false);
  const [notifModalOpen, setNotifModalOpen] = useState(false);

  const [pairingInfo, setPairingInfo] = useState<RemoteShareInfo | null>(null);
  const [browserShare, setBrowserShare] = useState<BrowserShareSummary | null>(null);
  const [copiedUrl, setCopiedUrl] = useState<string | null>(null);
  const [pairCodeInput, setPairCodeInput] = useState("");
  const [manualAddr, setManualAddr] = useState("");
  const [manualName, setManualName] = useState("");
  const [manualPlatform, setManualPlatform] = useState<Platform>("android");
  const [saveDirOverride, setSaveDirOverride] = useState("");
  const [clipText, setClipText] = useState("");
  const [statusBanner, setStatusBanner] = useState<string | null>(null);
  const [pingResult, setPingResult] = useState<ConnectionDiagnostics | null>(null);
  const [historyFilter, setHistoryFilter] = useState<"all" | "sender" | "receiver">("all");
  const [refreshing, setRefreshing] = useState(false);

  const resolvedTheme = useMemo(() => {
    const pref: ThemePreference = config?.theme ?? "light";
    if (pref === "light" || pref === "dark") return pref;
    if (typeof window !== "undefined" && window.matchMedia?.("(prefers-color-scheme: dark)").matches) {
      return "dark";
    }
    return "light";
  }, [config?.theme]);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", resolvedTheme);
  }, [resolvedTheme]);

  const refreshAll = useCallback(async () => {
    try {
      const [id, devs, txs, reqs, hist, clips, cfg, diag, notifs] = await Promise.all([
        bridge.getIdentity(),
        bridge.listDevices(),
        bridge.listTransfers(),
        bridge.listIncomingRequests(),
        bridge.listHistory(),
        bridge.listClipboard(),
        bridge.getConfig(),
        bridge.diagnostics(),
        bridge.listNotifications(),
      ]);
      setIdentity(id);
      setDevices(devs);
      setTransfers(txs);
      setIncoming(reqs);
      setHistory(hist);
      setClipboardItems(clips);
      setConfig(cfg);
      setSettingsDraft(cfg);
      setSaveDirOverride(cfg.download_dir);
      setDiagnostics(diag);
      setNotifications(notifs.slice(0, 6));
    } catch (e) {
      setStatusBanner(String(e));
    }
  }, [bridge]);

  useEffect(() => {
    void refreshAll();
    let unsub: (() => void) | undefined;
    bridge
      .subscribe(
        (ev) => {
          if (ev.type === "device_updated") {
            setDevices((prev) => {
              const rest = prev.filter((d) => d.device_id !== ev.device.device_id);
              return [ev.device, ...rest];
            });
          } else if (ev.type === "device_lost") {
            setDevices((prev) => prev.filter((d) => d.device_id !== ev.device_id));
          } else if (ev.type === "incoming_transfer") {
            setIncoming((prev) => [ev.request, ...prev.filter((r) => r.transfer_id !== ev.request.transfer_id)]);
            setReceiveModalOpen(true);
          } else if (ev.type === "transfer_updated") {
            setTransfers((prev) => [ev.transfer, ...prev.filter((t) => t.transfer_id !== ev.transfer.transfer_id)]);
            if (["completed", "failed", "canceled", "rejected"].includes(ev.transfer.state)) {
              void bridge.listHistory().then(setHistory);
            }
          } else if (ev.type === "clipboard_received") {
            setClipboardItems((prev) => [ev.entry, ...prev]);
          } else if (ev.type === "notification") {
            setNotifications((prev) => [ev.notification, ...prev].slice(0, 6));
          } else if (ev.type === "diagnostics_updated") {
            void bridge.diagnostics().then(setDiagnostics);
          }
        },
        (paths) => {
          setStagedPaths((prev) => Array.from(new Set([...prev, ...paths])));
          setBrowserShare(null);
          setSendModalOpen(true);
        }
      )
      .then((fn) => {
        unsub = fn;
      });
    return () => {
      unsub?.();
    };
  }, [bridge, refreshAll]);

  const handleRefreshNearby = async () => {
    setRefreshing(true);
    try {
      const updated = await bridge.refreshDiscovery();
      setDevices(updated);
    } catch (e) {
      setStatusBanner(String(e));
    } finally {
      window.setTimeout(() => setRefreshing(false), 350);
    }
  };

  const openReceiveModal = async () => {
    try {
      setBrowserShare(null);
      const info = await bridge.createRemoteShare(300);
      setPairingInfo(info);
      setReceiveModalOpen(true);
    } catch (e) {
      setStatusBanner(String(e));
    }
  };

  const openSendToDevice = async (deviceId?: string) => {
    setBrowserShare(null);
    if (deviceId) {
      setSelectedRecipientIds([deviceId]);
    }
    setSendModalOpen(true);
  };

  const handlePairCodeOrUri = async () => {
    if (!pairCodeInput.trim()) return;
    try {
      const dev = await bridge.pairWithRemoteCode(pairCodeInput.trim());
      setDevices((prev) => [dev, ...prev.filter((d) => d.device_id !== dev.device_id)]);
      setSelectedRecipientIds((prev) => Array.from(new Set([...prev, dev.device_id])));
      setPairCodeInput("");
      setConnectModalOpen(false);
      setStatusBanner(`Paired securely with ${dev.display_name}`);
    } catch (e) {
      setStatusBanner(String(e));
    }
  };

  const handleManualAdd = async () => {
    if (!manualAddr.trim()) return;
    try {
      const dev = await bridge.registerManualPeer(
        `manual-${manualAddr.trim()}`,
        manualName.trim() || manualAddr.trim(),
        manualPlatform,
        manualAddr.trim()
      );
      setDevices((prev) => [dev, ...prev.filter((d) => d.device_id !== dev.device_id)]);
      setManualAddr("");
      setManualName("");
      setConnectModalOpen(false);
      setStatusBanner(`Added peer ${dev.display_name}`);
    } catch (e) {
      setStatusBanner(String(e));
    }
  };

  const handlePickFiles = async () => {
    const picked = await bridge.pickFiles();
    if (picked.length > 0) {
      setStagedPaths((prev) => Array.from(new Set([...prev, ...picked])));
      setBrowserShare(null);
      setSendModalOpen(true);
    }
  };

  const handlePickFolders = async () => {
    const picked = await bridge.pickFolder();
    if (picked.length > 0) {
      setStagedPaths((prev) => Array.from(new Set([...prev, ...picked])));
      setBrowserShare(null);
      setSendModalOpen(true);
    }
  };

  const handleStartTransfer = async () => {
    if (stagedPaths.length === 0 || selectedRecipientIds.length === 0) return;
    try {
      await bridge.sendFiles(selectedRecipientIds, stagedPaths, priority);
      setStagedPaths([]);
      setBrowserShare(null);
      setSendModalOpen(false);
      setTab("transfers");
      setStatusBanner(`Started encrypted transfer to ${selectedRecipientIds.length} device(s)`);
    } catch (e) {
      setStatusBanner(String(e));
    }
  };

  const handleCreateBrowserShare = async (paths: string[]) => {
    try {
      const summary = await bridge.createBrowserShareLink(paths, 1800);
      setBrowserShare(summary);
    } catch (e) {
      setStatusBanner(String(e));
    }
  };

  const handleSendClipboard = async () => {
    if (!clipText.trim() || selectedRecipientIds.length === 0) return;
    try {
      const entry = await bridge.sendClipboard(selectedRecipientIds[0], clipText);
      setClipboardItems((prev) => [entry, ...prev]);
      setClipText("");
      setStatusBanner("Clipboard snippet sent");
    } catch (e) {
      setStatusBanner(String(e));
    }
  };

  const handleApplyConfig = async (next: AnythingConfig) => {
    setConfig(next);
    setSettingsDraft(next);
    try {
      const saved = await bridge.updateConfig(next);
      setConfig(saved);
      setSettingsDraft(saved);
      setSaveDirOverride(saved.download_dir);
      const id = await bridge.getIdentity();
      setIdentity(id);
      setStatusBanner("Settings saved & applied");
    } catch (e) {
      setStatusBanner(String(e));
    }
  };

  const copyText = async (val: string) => {
    try {
      await navigator.clipboard.writeText(val);
      setCopiedUrl(val);
      window.setTimeout(() => setCopiedUrl(null), 1800);
    } catch {
      setStatusBanner("Clipboard copy unavailable in this window");
    }
  };

  const hasUnsavedTextEdits =
    config != null &&
    settingsDraft != null &&
    (config.device_name !== settingsDraft.device_name ||
      config.download_dir !== settingsDraft.download_dir ||
      (config.relay_url ?? "") !== (settingsDraft.relay_url ?? "") ||
      (config.signaling_url ?? "") !== (settingsDraft.signaling_url ?? "") ||
      (config.session_scope ?? "") !== (settingsDraft.session_scope ?? ""));

  const activeTransfers = transfers.filter((t) =>
    ["queued", "awaiting_acceptance", "active", "paused"].includes(t.state)
  );

  const navItems: Array<{ id: NavTab; label: string; icon: React.ReactNode; badge?: number }> = [
    { id: "home", label: "Home", icon: <Home size={18} /> },
    { id: "transfers", label: "Transfers", icon: <ArrowRightLeft size={18} />, badge: activeTransfers.length || undefined },
    { id: "devices", label: "Devices", icon: <Laptop size={18} />, badge: devices.length || undefined },
    { id: "history", label: "History", icon: <History size={18} /> },
    { id: "settings", label: "Settings", icon: <Settings size={18} /> },
  ];

  const toggleRecipient = (id: string) => {
    setSelectedRecipientIds((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]
    );
  };

  return (
    <div style={{ display: "flex", height: "100%", minHeight: 0, overflow: "hidden" }}>
      {/* Clean 5-item Lavender Sidebar matching reference UI */}
      <aside
        style={{
          width: 220,
          flexShrink: 0,
          background: "var(--any-sidebar)",
          borderRight: "1px solid var(--any-border)",
          display: "flex",
          flexDirection: "column",
          justifyContent: "space-between",
          padding: "18px 14px",
        }}
      >
        <div>
          <div style={{ display: "flex", alignItems: "center", gap: 10, padding: "4px 6px 22px" }}>
            <AnythingLogo size={32} />
            <span style={{ fontWeight: 700, fontSize: 17, letterSpacing: "-0.02em" }}>Anything</span>
          </div>

          <nav aria-label="Primary Navigation" style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            {navItems.map((item) => {
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setTab(item.id)}
                  className="any-btn"
                  style={{
                    justifyContent: "space-between",
                    width: "100%",
                    padding: "10px 12px",
                    borderRadius: 12,
                    background: active ? "var(--any-surface-highlight)" : "transparent",
                    color: active ? "var(--any-text)" : "var(--any-text-secondary)",
                    fontWeight: active ? 600 : 500,
                  }}
                >
                  <span style={{ display: "flex", alignItems: "center", gap: 11 }}>
                    {item.icon}
                    {item.label}
                  </span>
                  {item.badge != null && (
                    <span className="any-badge any-badge--accent any-tabular">{item.badge}</span>
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
          <div style={{ display: "flex", gap: 6 }}>
            <Button
              variant="secondary"
              size="sm"
              style={{ flex: 1 }}
              onClick={() => setNotifModalOpen(true)}
              aria-label="Notifications"
            >
              <Bell size={14} /> Alerts
              {notifications.length > 0 && <span className="any-tabular">({notifications.length})</span>}
            </Button>
            <Button
              variant="secondary"
              size="sm"
              aria-label="Toggle theme"
              onClick={() =>
                config &&
                void handleApplyConfig({
                  ...config,
                  theme: resolvedTheme === "dark" ? "light" : "dark",
                })
              }
            >
              {resolvedTheme === "dark" ? <Sun size={14} /> : <Moon size={14} />}
            </Button>
          </div>
          <div style={{ fontSize: 11, color: "var(--any-text-muted)", padding: "0 4px" }}>
            <span className="any-mono">{identity?.fingerprint_short ?? "—"}</span> ·{" "}
            <span className="any-tabular">:{identity?.listen_port ?? 48720}</span>
          </div>
          <div style={{ fontSize: 11, color: "var(--any-text-muted)", padding: "0 4px" }}>
            Created by <strong>Yaswanth.B</strong>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main style={{ flex: 1, minWidth: 0, overflowY: "auto", position: "relative" }}>
        <div
          aria-hidden="true"
          style={{
            position: "absolute",
            top: 0,
            left: 0,
            right: 0,
            height: 220,
            background:
              resolvedTheme === "light"
                ? "radial-gradient(120% 90% at 50% 0%, #EAD9FF 0%, rgba(251,249,255,0) 75%)"
                : "radial-gradient(120% 90% at 50% 0%, rgba(199,136,255,0.2) 0%, rgba(14,10,21,0) 75%)",
            pointerEvents: "none",
          }}
        />

        <div style={{ position: "relative", maxWidth: 860, margin: "0 auto", padding: "24px 28px 36px" }}>
          {!bridge.isNative && (
            <Card
              padding="9px 14px"
              style={{
                marginBottom: 14,
                background: "var(--any-warning-soft)",
                borderColor: "transparent",
                fontSize: 12.5,
              }}
            >
              Browser UI preview mode — launch the Tauri desktop executable (`anything-desktop`) for live LAN/Relay encrypted transfers.
            </Card>
          )}

          {statusBanner && (
            <Card
              padding="10px 14px"
              style={{
                marginBottom: 14,
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
              }}
            >
              <span style={{ fontSize: 13 }}>{statusBanner}</span>
              <Button size="sm" variant="ghost" onClick={() => setStatusBanner(null)}>
                Dismiss
              </Button>
            </Card>
          )}

          {/* HOME TAB matching reference UI */}
          {tab === "home" && (
            <div style={{ display: "grid", gap: 22 }}>
              <div style={{ textAlign: "center", paddingTop: 6 }}>
                <div style={{ display: "inline-flex", justifyContent: "center", marginBottom: 10 }}>
                  <AnythingLogo size={52} />
                </div>
                <h1 style={{ margin: 0, fontSize: 28, fontWeight: 800, letterSpacing: "-0.03em" }}>
                  Anything
                </h1>
                <p style={{ margin: "3px 0 0", fontSize: 14, color: "var(--any-text-secondary)" }}>
                  Share anything. With any device.
                </p>
              </div>

              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(240px, 1fr))", gap: 14 }}>
                <button
                  type="button"
                  className="any-action-send"
                  onClick={() => void openSendToDevice()}
                >
                  <div style={{ display: "flex", alignItems: "center", gap: 16 }}>
                    <div
                      style={{
                        width: 44,
                        height: 44,
                        borderRadius: 12,
                        background: "rgba(255, 255, 255, 0.16)",
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "center",
                      }}
                    >
                      <ArrowUpFromLine size={22} />
                    </div>
                    <div>
                      <div style={{ fontSize: 19, fontWeight: 700, letterSpacing: "-0.02em" }}>Send</div>
                      <div style={{ fontSize: 12.5, opacity: 0.9, marginTop: 2 }}>
                        Share files to a device
                      </div>
                    </div>
                  </div>
                </button>

                <button
                  type="button"
                  className="any-action-receive"
                  onClick={() => void openReceiveModal()}
                >
                  <div style={{ display: "flex", alignItems: "center", gap: 16 }}>
                    <div
                      style={{
                        width: 44,
                        height: 44,
                        borderRadius: 12,
                        background: "var(--any-accent-soft)",
                        color: "var(--any-accent)",
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "center",
                      }}
                    >
                      <ArrowDownToLine size={22} />
                    </div>
                    <div>
                      <div style={{ fontSize: 19, fontWeight: 700, letterSpacing: "-0.02em" }}>
                        Receive
                        {incoming.length > 0 && (
                          <span className="any-badge any-badge--accent" style={{ marginLeft: 8 }}>
                            {incoming.length} incoming
                          </span>
                        )}
                      </div>
                      <div style={{ fontSize: 12.5, color: "var(--any-text-muted)", marginTop: 2 }}>
                        Get files from a device
                      </div>
                    </div>
                  </div>
                </button>
              </div>

              <section>
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    marginBottom: 10,
                  }}
                >
                  <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                    <Radio size={17} />
                    <h2 style={{ margin: 0, fontSize: 15.5, fontWeight: 700 }}>Nearby Devices</h2>
                  </div>
                  <button
                    type="button"
                    className="any-btn any-btn--ghost any-btn--sm"
                    style={{ color: "var(--any-accent)" }}
                    onClick={() => void handleRefreshNearby()}
                  >
                    <RefreshCw size={14} className={refreshing ? "spin" : ""} />
                    Refresh
                  </button>
                </div>

                <Card padding="8px" style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      padding: "11px 14px",
                      borderRadius: 12,
                      background: "var(--any-surface-highlight)",
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
                      <div
                        style={{
                          width: 38,
                          height: 38,
                          borderRadius: 10,
                          background: "var(--any-surface)",
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "center",
                        }}
                      >
                        <PlatformIcon platform={identity?.platform ?? "windows"} />
                      </div>
                      <span
                        style={{
                          width: 8,
                          height: 8,
                          borderRadius: "50%",
                          background: "var(--any-success)",
                        }}
                      />
                      <div>
                        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                          <strong style={{ fontSize: 14 }}>{identity?.display_name ?? "My Device"}</strong>
                          <span className="any-badge any-badge--accent">This device</span>
                        </div>
                        <div style={{ fontSize: 12, color: "var(--any-text-muted)" }}>
                          {platformLabel(identity?.platform ?? "windows")}
                          {config?.relay_url ? " · Remote Relay Ready" : ""}
                        </div>
                      </div>
                    </div>
                  </div>

                  {devices.length === 0 ? (
                    <div style={{ padding: "14px 16px", fontSize: 13, color: "var(--any-text-muted)" }}>
                      Scanning Wi-Fi via mDNS & UDP beacon... Open <strong>Receive</strong> to show your QR / Browser Share link, or go to <strong>Devices</strong> to connect remotely.
                    </div>
                  ) : (
                    devices.map((d) => (
                      <div
                        key={d.device_id}
                        style={{
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          padding: "11px 14px",
                          borderRadius: 12,
                        }}
                      >
                        <div style={{ display: "flex", alignItems: "center", gap: 12, minWidth: 0 }}>
                          <div
                            style={{
                              width: 38,
                              height: 38,
                              borderRadius: 10,
                              background: "var(--any-surface-muted)",
                              display: "flex",
                              alignItems: "center",
                              justifyContent: "center",
                            }}
                          >
                            <PlatformIcon platform={d.platform} />
                          </div>
                          <span
                            style={{
                              width: 8,
                              height: 8,
                              borderRadius: "50%",
                              background:
                                d.status === "offline"
                                  ? "var(--any-text-muted)"
                                  : d.status === "stale"
                                    ? "var(--any-warning)"
                                    : "var(--any-success)",
                            }}
                          />
                          <div style={{ minWidth: 0 }}>
                            <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                              <strong style={{ fontSize: 14 }}>{d.display_name}</strong>
                              {d.trusted && (
                                <span className="any-badge any-badge--success">
                                  <ShieldCheck size={11} /> Trusted
                                </span>
                              )}
                            </div>
                            <div style={{ fontSize: 12, color: "var(--any-text-muted)" }}>
                              {platformLabel(d.platform)} · {d.status === "offline" ? "Offline" : "Online"}
                            </div>
                          </div>
                        </div>

                        <Button
                          size="sm"
                          variant="secondary"
                          onClick={() => void openSendToDevice(d.device_id)}
                        >
                          <ArrowRight size={13} /> Send
                        </Button>
                      </div>
                    ))
                  )}
                </Card>
              </section>

              <DropZone
                active={dropActive}
                onClick={() => void handlePickFiles()}
                onDragOver={(e) => {
                  e.preventDefault();
                  setDropActive(true);
                }}
                onDragLeave={() => setDropActive(false)}
                onDrop={(e) => {
                  e.preventDefault();
                  setDropActive(false);
                  // Native Tauri DragDropEvent provides full OS paths via `anything://files-dropped`.
                }}
                title="Drag & drop files here to send"
                subtitle="or click here / Send to choose files."
              />
            </div>
          )}

          {/* TRANSFERS TAB */}
          {tab === "transfers" && (
            <div style={{ display: "grid", gap: 16 }}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                <h2 style={{ margin: 0, fontSize: 20, fontWeight: 700 }}>Transfers</h2>
                <Button size="sm" variant="primary" onClick={() => void openSendToDevice()}>
                  <Send size={14} /> New Transfer
                </Button>
              </div>
              <TransferQueuePanel
                transfers={transfers}
                onPause={(id) => void bridge.pauseTransfer(id)}
                onResume={(id) => void bridge.resumeOrRetryTransfer(id)}
                onRetry={(id) => void bridge.resumeOrRetryTransfer(id)}
                onCancel={(id) => void bridge.cancelTransfer(id)}
              />

              {clipboardItems.length > 0 && (
                <Card>
                  <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 10 }}>
                    <Clipboard size={16} />
                    <strong>Shared Clipboard & Text Snippets</strong>
                  </div>
                  <div style={{ display: "grid", gap: 8 }}>
                    {clipboardItems.slice(0, 8).map((c) => (
                      <div
                        key={c.clip_id}
                        style={{
                          display: "flex",
                          justifyContent: "space-between",
                          alignItems: "center",
                          gap: 10,
                          padding: "8px 10px",
                          borderRadius: 10,
                          background: "var(--any-surface-muted)",
                        }}
                      >
                        <div style={{ minWidth: 0 }}>
                          <div style={{ fontSize: 13, wordBreak: "break-word" }}>{c.text}</div>
                          <div style={{ fontSize: 11.5, color: "var(--any-text-muted)" }}>
                            {c.direction === "sent" ? "To" : "From"} {c.peer_name} · {formatTimestamp(c.timestamp_unix_ms)}
                          </div>
                        </div>
                        <Button size="sm" variant="secondary" onClick={() => void copyText(c.text)}>
                          {copiedUrl === c.text ? <Check size={12} /> : <Copy size={12} />}
                          {copiedUrl === c.text ? "Copied" : "Copy"}
                        </Button>
                      </div>
                    ))}
                  </div>
                </Card>
              )}
            </div>
          )}

          {/* DEVICES TAB */}
          {tab === "devices" && (
            <div style={{ display: "grid", gap: 14 }}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 8 }}>
                <h2 style={{ margin: 0, fontSize: 20, fontWeight: 700 }}>Devices ({devices.length})</h2>
                <div style={{ display: "flex", gap: 8 }}>
                  <Button size="sm" variant="secondary" onClick={() => void handleRefreshNearby()}>
                    <RefreshCw size={14} /> Refresh
                  </Button>
                  <Button size="sm" variant="primary" onClick={() => setConnectModalOpen(true)}>
                    <QrCode size={14} /> Connect / Pair Device
                  </Button>
                </div>
              </div>
              {devices.length === 0 ? (
                <Card>
                  <div style={{ fontSize: 13, color: "var(--any-text-muted)" }}>
                    No remote peers registered yet. Click <strong>Connect / Pair Device</strong> to pair by Short Code, Pairing URI, or Manual IP/Domain.
                  </div>
                </Card>
              ) : (
                devices.map((d) => (
                  <div key={d.device_id} style={{ display: "grid", gap: 8 }}>
                    <DeviceCard
                      device={d}
                      onSend={() => void openSendToDevice(d.device_id)}
                      onPing={async () => {
                        try {
                          const diag = await bridge.pingDevice(d.device_id);
                          setPingResult(diag);
                          await refreshAll();
                        } catch (e) {
                          setStatusBanner(String(e));
                        }
                      }}
                      onTrust={
                        !d.trusted
                          ? async () => {
                              try {
                                await bridge.trustDiscoveredDevice(d.device_id);
                                await refreshAll();
                              } catch (e) {
                                setStatusBanner(String(e));
                              }
                            }
                          : undefined
                      }
                      onRevokeTrust={async () => {
                        await bridge.revokeTrustedDevice(d.device_id);
                        await refreshAll();
                      }}
                      onForget={async () => {
                        await bridge.forgetDevice(d.device_id);
                        await refreshAll();
                      }}
                    />
                    {d.trusted && (
                      <Card padding="10px 14px" style={{ display: "flex", gap: 18, flexWrap: "wrap", alignItems: "center" }}>
                        <span style={{ fontSize: 12.5, display: "flex", alignItems: "center", gap: 6 }}>
                          <ShieldCheck size={14} /> Permissions for {d.display_name}:
                        </span>
                        <label style={{ fontSize: 12.5, display: "flex", alignItems: "center", gap: 6 }}>
                          <input
                            type="checkbox"
                            checked={d.auto_accept_transfers}
                            onChange={(e) =>
                              void bridge
                                .updateTrustPermissions(d.device_id, e.target.checked, undefined)
                                .then(refreshAll)
                            }
                          />
                          Auto-accept transfers
                        </label>
                        <label style={{ fontSize: 12.5, display: "flex", alignItems: "center", gap: 6 }}>
                          <input
                            type="checkbox"
                            checked={d.allow_clipboard}
                            onChange={(e) =>
                              void bridge
                                .updateTrustPermissions(d.device_id, undefined, e.target.checked)
                                .then(refreshAll)
                            }
                          />
                          Allow clipboard sharing
                        </label>
                      </Card>
                    )}
                  </div>
                ))
              )}
              {pingResult && (
                <Card>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <strong>Connection Diagnostics ({pingResult.active_tier})</strong>
                    <span className="any-badge any-badge--success any-tabular">{pingResult.rtt_ms} ms RTT</span>
                  </div>
                  <pre className="any-mono" style={{ fontSize: 11.5, marginTop: 8, overflowX: "auto" }}>
                    {JSON.stringify(pingResult, null, 2)}
                  </pre>
                </Card>
              )}
            </div>
          )}

          {/* HISTORY TAB */}
          {tab === "history" && (
            <div style={{ display: "grid", gap: 12 }}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 8 }}>
                <h2 style={{ margin: 0, fontSize: 20, fontWeight: 700 }}>History</h2>
                <div style={{ display: "flex", gap: 6 }}>
                  {(["all", "sender", "receiver"] as const).map((f) => (
                    <Button
                      key={f}
                      size="sm"
                      variant={historyFilter === f ? "primary" : "secondary"}
                      onClick={() => setHistoryFilter(f)}
                    >
                      {f === "all" ? "All" : f === "sender" ? "Sent" : "Received"}
                    </Button>
                  ))}
                  <Button
                    size="sm"
                    variant="danger"
                    onClick={async () => {
                      await bridge.clearHistory();
                      setHistory([]);
                    }}
                  >
                    Clear
                  </Button>
                </div>
              </div>

              {history.length === 0 ? (
                <Card>
                  <div style={{ fontSize: 13, color: "var(--any-text-muted)" }}>No transfer history recorded yet.</div>
                </Card>
              ) : (
                history
                  .filter((h) => historyFilter === "all" || h.role === historyFilter)
                  .map((h) => (
                    <Card key={`${h.transfer_id}-${h.timestamp_unix_ms}`} padding="14px 16px">
                      <div style={{ display: "flex", justifyContent: "space-between", gap: 12, flexWrap: "wrap" }}>
                        <div>
                          <div style={{ fontWeight: 600 }}>{h.items.join(", ")}</div>
                          <div style={{ fontSize: 12, color: "var(--any-text-muted)", marginTop: 3 }}>
                            {h.role === "sender" ? "Sent to" : "Received from"} <strong>{h.peer_name}</strong> ·{" "}
                            {formatTimestamp(h.timestamp_unix_ms)}
                          </div>
                          {h.saved_paths.length > 0 && (
                            <div style={{ display: "flex", alignItems: "center", gap: 8, marginTop: 6, flexWrap: "wrap" }}>
                              <span className="any-mono" style={{ fontSize: 11.5, color: "var(--any-text-secondary)" }}>
                                Saved: {h.saved_paths[0]}
                              </span>
                              <Button
                                size="sm"
                                variant="secondary"
                                onClick={() => void bridge.openFolder(h.saved_paths[0])}
                              >
                                <FolderOpen size={12} /> Open Folder
                              </Button>
                            </div>
                          )}
                        </div>
                        <div style={{ textAlign: "right" }}>
                          <span className={`any-badge ${h.status === "completed" ? "any-badge--success" : "any-badge--danger"}`}>
                            {h.status}
                          </span>
                          <div className="any-tabular" style={{ fontSize: 12, color: "var(--any-text-secondary)", marginTop: 6 }}>
                            {formatBytes(h.total_bytes)} · {formatSpeed(h.average_speed_bytes_per_sec)}
                          </div>
                        </div>
                      </div>
                    </Card>
                  ))
              )}
            </div>
          )}

          {/* SETTINGS TAB */}
          {tab === "settings" && config && settingsDraft && (
            <div style={{ display: "grid", gap: 16 }}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 8 }}>
                <h2 style={{ margin: 0, fontSize: 20, fontWeight: 700 }}>Settings</h2>
                <Button
                  size="sm"
                  variant={hasUnsavedTextEdits ? "primary" : "secondary"}
                  disabled={!hasUnsavedTextEdits}
                  onClick={() => void handleApplyConfig(settingsDraft)}
                >
                  {hasUnsavedTextEdits ? "Save & Apply Changes" : "Saved"}
                </Button>
              </div>

              <SettingsPanel title="Identity & Storage" description="Local device identity and default receive location">
                <SettingRow
                  label="Device Name"
                  hint="Re-announced live on Wi-Fi discovery after saving"
                  control={
                    <input
                      className="any-input"
                      value={settingsDraft.device_name}
                      onChange={(e) => setSettingsDraft({ ...settingsDraft, device_name: e.target.value })}
                    />
                  }
                />
                <SettingRow
                  label="Download Location"
                  control={
                    <div style={{ display: "flex", gap: 6 }}>
                      <input
                        className="any-input"
                        value={settingsDraft.download_dir}
                        onChange={(e) => setSettingsDraft({ ...settingsDraft, download_dir: e.target.value })}
                      />
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={async () => {
                          const picked = await bridge.pickSaveFolder();
                          if (picked) {
                            const updated = { ...settingsDraft, download_dir: picked };
                            setSettingsDraft(updated);
                            await handleApplyConfig(updated);
                          }
                        }}
                      >
                        Browse
                      </Button>
                    </div>
                  }
                />
                <SettingRow
                  label="Filename Conflict Policy"
                  control={
                    <select
                      className="any-select"
                      value={config.conflict_policy}
                      onChange={(e) =>
                        void handleApplyConfig({
                          ...settingsDraft,
                          conflict_policy: e.target.value as AnythingConfig["conflict_policy"],
                        })
                      }
                    >
                      <option value="rename">Rename (file (1).ext)</option>
                      <option value="skip">Skip existing</option>
                      <option value="overwrite">Overwrite</option>
                    </select>
                  }
                />
              </SettingsPanel>

              <SettingsPanel
                title="Local Discovery, Remote Anywhere & Browser Share"
                description="Works locally over mDNS/UDP and across the internet via Relay/Signaling or Browser Share links"
              >
                <SettingRow
                  label="Enable mDNS / DNS-SD Discovery"
                  control={
                    <ToggleSwitch
                      checked={config.enable_mdns}
                      label="Toggle mDNS"
                      onChange={(v) => void handleApplyConfig({ ...settingsDraft, enable_mdns: v })}
                    />
                  }
                />
                <SettingRow
                  label="Enable Multi-Interface UDP LAN Beacon"
                  control={
                    <ToggleSwitch
                      checked={config.enable_udp_beacon}
                      label="Toggle UDP beacon"
                      onChange={(v) => void handleApplyConfig({ ...settingsDraft, enable_udp_beacon: v })}
                    />
                  }
                />
                <SettingRow
                  label="Enable Browser Share Portal"
                  hint={`Allows Chrome/Safari on iPhone, Android, macOS, or Linux to transfer via HTTP port ${identity?.web_portal_port ?? config.web_portal_port}`}
                  control={
                    <ToggleSwitch
                      checked={config.enable_web_portal}
                      label="Toggle Browser Portal"
                      onChange={(v) => void handleApplyConfig({ ...settingsDraft, enable_web_portal: v })}
                    />
                  }
                />
                <SettingRow
                  label="Remote Relay WebSocket URL (Send/Receive Anywhere)"
                  hint="Set ws:// or wss:// to your anything-relay host for cross-network cellular/WAN encrypted transfers"
                  control={
                    <input
                      className="any-input any-mono"
                      placeholder="wss://relay.example.org:48722"
                      value={settingsDraft.relay_url ?? ""}
                      onChange={(e) =>
                        setSettingsDraft({
                          ...settingsDraft,
                          relay_url: e.target.value.trim() || null,
                        })
                      }
                    />
                  }
                />
                <SettingRow
                  label="Signaling WebSocket URL (Short-Code Rendezvous)"
                  hint="Allows publishing and resolving short pairing codes (ANY-XXXX-YYYY) from anywhere"
                  control={
                    <input
                      className="any-input any-mono"
                      placeholder="wss://signal.example.org:48723"
                      value={settingsDraft.signaling_url ?? ""}
                      onChange={(e) =>
                        setSettingsDraft({
                          ...settingsDraft,
                          signaling_url: e.target.value.trim() || null,
                        })
                      }
                    />
                  }
                />
                <SettingRow
                  label="Allow Auto-Accept from Explicitly Trusted Devices"
                  control={
                    <ToggleSwitch
                      checked={config.auto_accept_trusted}
                      label="Toggle auto accept"
                      onChange={(v) => void handleApplyConfig({ ...settingsDraft, auto_accept_trusted: v })}
                    />
                  }
                />
                <SettingRow
                  label="Desktop Notifications"
                  control={
                    <ToggleSwitch
                      checked={config.notifications_enabled}
                      label="Toggle notifications"
                      onChange={(v) => void handleApplyConfig({ ...settingsDraft, notifications_enabled: v })}
                    />
                  }
                />
                <SettingRow
                  label="Start on Windows Login"
                  control={
                    <ToggleSwitch
                      checked={config.start_on_boot}
                      label="Toggle startup"
                      onChange={(v) => void handleApplyConfig({ ...settingsDraft, start_on_boot: v })}
                    />
                  }
                />
                <SettingRow
                  label="Theme"
                  control={
                    <select
                      className="any-select"
                      value={config.theme}
                      onChange={(e) =>
                        void handleApplyConfig({ ...settingsDraft, theme: e.target.value as ThemePreference })
                      }
                    >
                      <option value="light">Light (Default)</option>
                      <option value="dark">Dark</option>
                      <option value="system">System</option>
                    </select>
                  }
                />
              </SettingsPanel>

              {diagnostics && (
                <SettingsPanel title="Engine Diagnostics" description="Sanitized runtime state — contains zero private keys">
                  <pre className="any-mono" style={{ margin: 0, fontSize: 11.5, overflowX: "auto" }}>
                    {JSON.stringify(diagnostics, null, 2)}
                  </pre>
                </SettingsPanel>
              )}

              <SettingsPanel title="About & Open-Source License">
                <div style={{ fontSize: 13, color: "var(--any-text-secondary)", display: "grid", gap: 6 }}>
                  <div>
                    <strong>Anything v0.1.0</strong> — Created &amp; signed by <strong>Yaswanth.B</strong> · MIT License.
                  </div>
                  <div>
                    End-to-end encrypted universal sharing powered by Rust, Tauri 2, React, Ed25519/X25519/ChaCha20-Poly1305, BLAKE3, mDNS-SD, and WebSocket Relay/Signaling.
                  </div>
                </div>
              </SettingsPanel>
            </div>
          )}
        </div>
      </main>

      {/* SEND MODAL */}
      <Modal
        open={sendModalOpen}
        title="Send Files, Folders, Text, or Link"
        subtitle="Send directly to paired/nearby devices or create a browser download link"
        onClose={() => setSendModalOpen(false)}
      >
        <div style={{ display: "grid", gap: 14 }}>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <Button size="sm" variant="primary" onClick={handlePickFiles}>
              Browse Files
            </Button>
            <Button size="sm" variant="secondary" onClick={handlePickFolders}>
              Browse Folder
            </Button>
            {stagedPaths.length > 0 && (
              <Button size="sm" variant="ghost" onClick={() => { setStagedPaths([]); setBrowserShare(null); }}>
                Clear ({stagedPaths.length})
              </Button>
            )}
          </div>

          <FileList
            items={stagedPaths.map((p) => ({
              name: p.split(/[\\/]/).pop() || p,
              path: p,
            }))}
            onRemove={(idx) => {
              setStagedPaths((prev) => prev.filter((_, i) => i !== idx));
              setBrowserShare(null);
            }}
          />

          <div>
            <div style={{ fontSize: 12.5, fontWeight: 600, marginBottom: 6 }}>
              Recipient Device(s)
            </div>
            {devices.length === 0 ? (
              <div style={{ fontSize: 12.5, color: "var(--any-text-muted)" }}>
                No peer devices listed yet. Pair one on the Devices tab or generate a Browser Share Link below.
              </div>
            ) : (
              <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                {devices.map((d) => {
                  const checked = selectedRecipientIds.includes(d.device_id);
                  return (
                    <label
                      key={d.device_id}
                      style={{
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "space-between",
                        padding: "8px 10px",
                        borderRadius: 10,
                        background: checked ? "var(--any-surface-highlight)" : "var(--any-surface-muted)",
                        cursor: "pointer",
                      }}
                    >
                      <span style={{ display: "flex", alignItems: "center", gap: 8 }}>
                        <input
                          type="checkbox"
                          checked={checked}
                          onChange={() => toggleRecipient(d.device_id)}
                        />
                        <strong>{d.display_name}</strong>
                        <span className="any-badge">{platformLabel(d.platform)}</span>
                      </span>
                    </label>
                  );
                })}
              </div>
            )}
          </div>

          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            <select
              className="any-select"
              style={{ width: 130 }}
              value={priority}
              onChange={(e) => setPriority(e.target.value as TransferPriority)}
            >
              <option value="high">High Priority</option>
              <option value="normal">Normal</option>
              <option value="low">Low Priority</option>
            </select>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <Button
                variant="secondary"
                disabled={stagedPaths.length === 0}
                onClick={() => void handleCreateBrowserShare(stagedPaths)}
              >
                <Globe size={14} /> Browser Link
              </Button>
              <Button
                variant="primary"
                disabled={stagedPaths.length === 0 || selectedRecipientIds.length === 0}
                onClick={handleStartTransfer}
              >
                <Send size={14} /> Start Transfer
              </Button>
            </div>
          </div>

          {browserShare && browserShare.urls[0] && (
            <Card padding="12px" style={{ background: "var(--any-surface-muted)" }}>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
                <strong style={{ fontSize: 13 }}>Browser Download & Upload Link</strong>
                <Button size="sm" variant="secondary" onClick={() => void copyText(browserShare.urls[0])}>
                  <Link2 size={12} /> Copy URL
                </Button>
              </div>
              <div className="any-mono" style={{ fontSize: 11.5, marginTop: 6, wordBreak: "break-all" }}>
                {browserShare.urls[0]}
              </div>
            </Card>
          )}

          <div style={{ borderTop: "1px solid var(--any-border)", paddingTop: 12 }}>
            <div style={{ fontSize: 12.5, fontWeight: 600, marginBottom: 6, display: "flex", alignItems: "center", gap: 6 }}>
              <Clipboard size={14} /> Send Clipboard / Text Snippet
            </div>
            <div style={{ display: "flex", gap: 8 }}>
              <input
                className="any-input"
                placeholder="Paste text or link..."
                value={clipText}
                onChange={(e) => setClipText(e.target.value)}
              />
              <Button
                size="sm"
                variant="secondary"
                disabled={!clipText.trim() || selectedRecipientIds.length === 0}
                onClick={handleSendClipboard}
              >
                Push
              </Button>
            </div>
          </div>
        </div>
      </Modal>

      {/* RECEIVE & QR MODAL (single clean place for receiving & showing own QR) */}
      <Modal
        open={receiveModalOpen}
        title="Receive Files & Pairing Code"
        subtitle="Accept incoming offers, let other devices scan your QR, or open a browser upload link"
        onClose={() => setReceiveModalOpen(false)}
      >
        <div style={{ display: "grid", gap: 16 }}>
          {incoming.length > 0 && (
            <div style={{ display: "grid", gap: 10 }}>
              <strong style={{ fontSize: 13.5 }}>Incoming Transfer Requests ({incoming.length})</strong>
              <div style={{ display: "flex", gap: 8 }}>
                <input
                  className="any-input"
                  placeholder="Save folder"
                  value={saveDirOverride}
                  onChange={(e) => setSaveDirOverride(e.target.value)}
                />
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={async () => {
                    const picked = await bridge.pickSaveFolder();
                    if (picked) setSaveDirOverride(picked);
                  }}
                >
                  Browse
                </Button>
              </div>
              {incoming.map((req) => (
                <Card key={req.transfer_id} padding="12px">
                  <div style={{ display: "flex", justifyContent: "space-between", marginBottom: 6 }}>
                    <div>
                      <strong>{req.sender_name}</strong>
                      <div className="any-mono" style={{ fontSize: 11, color: "var(--any-text-muted)" }}>
                        SAS: {req.sas_code} · {req.sender_fingerprint_short}
                      </div>
                    </div>
                    <span className="any-badge any-badge--accent any-tabular">{formatBytes(req.total_bytes)}</span>
                  </div>
                  <FileList
                    items={req.items.map((it) => ({
                      name: it.relative_path,
                      sizeBytes: it.size_bytes,
                    }))}
                  />
                  <div style={{ display: "flex", gap: 8, justifyContent: "flex-end", marginTop: 10 }}>
                    <Button
                      size="sm"
                      variant="danger"
                      onClick={async () => {
                        await bridge.rejectIncomingTransfer(req.transfer_id);
                        setIncoming((prev) => prev.filter((r) => r.transfer_id !== req.transfer_id));
                      }}
                    >
                      Reject
                    </Button>
                    <Button
                      size="sm"
                      variant="primary"
                      onClick={async () => {
                        await bridge.acceptIncomingTransfer(req.transfer_id, saveDirOverride || undefined);
                        setIncoming((prev) => prev.filter((r) => r.transfer_id !== req.transfer_id));
                        setReceiveModalOpen(false);
                        setTab("transfers");
                      }}
                    >
                      Accept & Save
                    </Button>
                  </div>
                </Card>
              ))}
            </div>
          )}

          {pairingInfo && (
            <>
              <QrCodeDisplay
                qrUri={pairingInfo.qr_uri}
                shortCode={pairingInfo.short_code}
                expiresAtUnixMs={pairingInfo.expires_at_unix_ms}
                onRefresh={openReceiveModal}
              />
              <div style={{ display: "flex", gap: 8, justifyContent: "center", flexWrap: "wrap" }}>
                <span className="any-badge">Local Wi-Fi Ready</span>
                <span className={`any-badge ${pairingInfo.has_relay ? "any-badge--success" : ""}`}>
                  {pairingInfo.has_relay ? "Remote Relay Enabled" : "Configure Relay URL in Settings for WAN"}
                </span>
                {pairingInfo.registered_with_signaling && (
                  <span className="any-badge any-badge--success">Short Code Live on Signaling</span>
                )}
              </div>
            </>
          )}

          <div style={{ borderTop: "1px solid var(--any-border)", paddingTop: 12, display: "grid", gap: 10 }}>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => void handleCreateBrowserShare([])}
            >
              <Globe size={14} /> Receive from Any Browser (Phone / PC without App)
            </Button>
            {browserShare && browserShare.urls[0] && (
              <Card padding="12px" style={{ background: "var(--any-surface-muted)" }}>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
                  <strong style={{ fontSize: 12.5 }}>Open this link in any browser to send files here:</strong>
                  <Button size="sm" variant="secondary" onClick={() => void copyText(browserShare.urls[0])}>
                    <Copy size={12} /> Copy
                  </Button>
                </div>
                <div className="any-mono" style={{ fontSize: 11.5, marginTop: 6, wordBreak: "break-all" }}>
                  {browserShare.urls[0]}
                </div>
              </Card>
            )}
          </div>
        </div>
      </Modal>

      {/* CONNECT / PAIR MODAL (single dedicated place for Short Code, URI, Manual IP) */}
      <Modal
        open={connectModalOpen}
        title="Connect or Pair Device"
        subtitle="Pair across Wi-Fi or the internet using a Short Code, QR URI, or IP/Domain endpoint"
        onClose={() => setConnectModalOpen(false)}
      >
        <div style={{ display: "grid", gap: 16 }}>
          <div>
            <label style={{ display: "block", fontSize: 12.5, fontWeight: 600, marginBottom: 6 }}>
              Enter Short Code (`ANY-XXXX-YYYY`) or Pairing URI (`anything://pair?...`)
            </label>
            <div style={{ display: "flex", gap: 8 }}>
              <input
                className="any-input"
                placeholder="ANY-XXXX-YYYY or anything://pair?v=1&..."
                value={pairCodeInput}
                onChange={(e) => setPairCodeInput(e.target.value)}
              />
              <Button variant="primary" onClick={handlePairCodeOrUri}>
                Pair
              </Button>
            </div>
          </div>

          <div style={{ borderTop: "1px solid var(--any-border)", paddingTop: 12 }}>
            <div style={{ fontSize: 12.5, fontWeight: 600, marginBottom: 8 }}>
              Or Connect by IP / Tailscale / Port-Forwarded Address
            </div>
            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
              <input
                className="any-input"
                placeholder="192.168.1.42 or host:48720"
                value={manualAddr}
                onChange={(e) => setManualAddr(e.target.value)}
              />
              <input
                className="any-input"
                placeholder="Device Name"
                value={manualName}
                onChange={(e) => setManualName(e.target.value)}
              />
            </div>
            <div style={{ display: "flex", gap: 8, marginTop: 8 }}>
              <select
                className="any-select"
                value={manualPlatform}
                onChange={(e) => setManualPlatform(e.target.value as Platform)}
              >
                <option value="android">Android</option>
                <option value="windows">Windows</option>
                <option value="macos">macOS</option>
                <option value="linux">Linux</option>
                <option value="ios">iOS</option>
              </select>
              <Button variant="secondary" onClick={handleManualAdd}>
                Add Peer
              </Button>
            </div>
          </div>
        </div>
      </Modal>

      {/* NOTIFICATIONS MODAL */}
      <Modal
        open={notifModalOpen}
        title="Notifications"
        onClose={() => setNotifModalOpen(false)}
      >
        {notifications.length === 0 ? (
          <div style={{ fontSize: 13, color: "var(--any-text-muted)" }}>No notifications yet.</div>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            {notifications.map((n) => (
              <Card key={n.id} padding="10px 12px">
                <div style={{ fontWeight: 600, fontSize: 13 }}>{n.title}</div>
                <div style={{ fontSize: 12, color: "var(--any-text-secondary)" }}>{n.body}</div>
              </Card>
            ))}
          </div>
        )}
      </Modal>

      {notifications.length > 0 && !notifModalOpen && (
        <div
          style={{
            position: "fixed",
            right: 18,
            bottom: 18,
            zIndex: 40,
            display: "flex",
            flexDirection: "column",
            gap: 8,
          }}
        >
          {notifications.slice(0, 2).map((n) => (
            <NotificationToast
              key={n.id}
              notification={n}
              onDismiss={(id) => setNotifications((prev) => prev.filter((x) => x.id !== id))}
            />
          ))}
        </div>
      )}
    </div>
  );
};
