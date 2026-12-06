import React, { useEffect, useMemo, useRef, useState } from "react";
import { Check, Copy, Download, Globe, Info, QrCode, Send, ShieldCheck, Wifi } from "lucide-react";
import { formatBytes, formatSpeed } from "@anything/shared";
import {
  AnythingLogo,
  Button,
  Card,
  DropZone,
  FileList,
  ProgressBar,
  ProgressRing,
  QrCodeDisplay,
} from "@anything/ui";
import {
  ReceivedWebFile,
  WebIncomingOffer,
  WebPeerInfo,
  WebRtcShareClient,
  WebTransferProgress,
} from "./webrtc/WebRtcShareClient";

function defaultSignalingUrl(): string {
  if (typeof window === "undefined") return "ws://127.0.0.1:48723";
  const qs = new URLSearchParams(window.location.search);
  const paramSig = qs.get("sig");
  if (paramSig) return paramSig;
  const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
  const host = window.location.hostname || "127.0.0.1";
  return `${proto}//${host}:48723`;
}

function initialRoomFromQuery(): { room: string; autoConnect: boolean } {
  if (typeof window === "undefined") {
    return { room: `ANY-${Math.random().toString(36).slice(2, 6).toUpperCase()}-WEB1`, autoConnect: false };
  }
  const qs = new URLSearchParams(window.location.search);
  const r = qs.get("room")?.trim();
  if (r) return { room: r, autoConnect: true };
  return { room: `ANY-${Math.random().toString(36).slice(2, 6).toUpperCase()}-WEB1`, autoConnect: false };
}

export const App: React.FC = () => {
  const initialRoom = useMemo(() => initialRoomFromQuery(), []);
  const [signalingUrl, setSignalingUrl] = useState(() => defaultSignalingUrl());
  const [roomId, setRoomId] = useState(initialRoom.room);
  const [turnUrl, setTurnUrl] = useState("");
  const [turnUser, setTurnUser] = useState("");
  const [turnCred, setTurnCred] = useState("");
  const [copiedLink, setCopiedLink] = useState(false);
  const [displayName, setDisplayName] = useState("Browser Device");
  const [status, setStatus] = useState("Not connected");
  const [peers, setPeers] = useState<WebPeerInfo[]>([]);
  const [files, setFiles] = useState<File[]>([]);
  const [incomingOffer, setIncomingOffer] = useState<WebIncomingOffer | null>(null);
  const [progress, setProgress] = useState<WebTransferProgress | null>(null);
  const [receivedFiles, setReceivedFiles] = useState<ReceivedWebFile[]>([]);
  const [clipText, setClipText] = useState("");
  const [receivedClips, setReceivedClips] = useState<Array<{ text: string; senderName: string }>>([]);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [dropActive, setDropActive] = useState(false);

  const fileInputRef = useRef<HTMLInputElement>(null);
  const folderInputRef = useRef<HTMLInputElement>(null);

  const client = useMemo(
    () =>
      new WebRtcShareClient({
        onStatus: setStatus,
        onPeersChanged: setPeers,
        onOffer: setIncomingOffer,
        onProgress: setProgress,
        onFileReceived: (f) => setReceivedFiles((prev) => [f, ...prev]),
        onClipboard: (text, senderName) => setReceivedClips((prev) => [{ text, senderName }, ...prev]),
        onError: setErrorMsg,
      }),
    []
  );

  const roomShareUrl = useMemo(() => {
    const base = typeof window !== "undefined" ? window.location.origin : "https://anything.local";
    return `${base}/?room=${encodeURIComponent(roomId)}&sig=${encodeURIComponent(signalingUrl)}`;
  }, [roomId, signalingUrl]);

  const handleConnect = async () => {
    setErrorMsg(null);
    const iceServers: RTCIceServer[] = [{ urls: "stun:stun.l.google.com:19302" }];
    if (turnUrl.trim()) {
      iceServers.push({
        urls: turnUrl.trim(),
        username: turnUser.trim() || undefined,
        credential: turnCred.trim() || undefined,
      });
    }
    await client.connect(signalingUrl, roomId, displayName, iceServers);
  };

  useEffect(() => {
    if (initialRoom.autoConnect) {
      void handleConnect();
    }
    return () => {
      client.disconnect();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const handleSend = async () => {
    setErrorMsg(null);
    try {
      await client.sendFiles(files);
      setFiles([]);
    } catch (e) {
      setErrorMsg(String(e));
    }
  };

  const pct =
    progress && progress.totalBytes > 0
      ? Math.min(100, (progress.bytesTransferred / progress.totalBytes) * 100)
      : progress?.done
        ? 100
        : 0;

  return (
    <div style={{ maxWidth: 1080, margin: "0 auto", padding: "28px 20px" }}>
      <header style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 12, marginBottom: 20, flexWrap: "wrap" }}>
        <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
          <AnythingLogo size={38} />
          <div>
            <h1 style={{ margin: 0, fontSize: 20, fontWeight: 700 }}>Anything Web</h1>
            <div style={{ fontSize: 12.5, color: "var(--any-text-muted)" }}>
              Share anything. With any device. · Created by Yaswanth.B
            </div>
          </div>
        </div>
        <span className="any-badge any-badge--accent">
          <Globe size={13} /> {status}
        </span>
      </header>

      <Card padding="12px 16px" style={{ marginBottom: 16, display: "flex", alignItems: "flex-start", gap: 10 }}>
        <Info size={17} style={{ color: "var(--any-accent)", flexShrink: 0, marginTop: 2 }} />
        <div style={{ fontSize: 12.5, color: "var(--any-text-secondary)" }}>
          <strong>Browser Sandbox Notice:</strong> Web browsers cannot broadcast raw mDNS/UDP discovery or listen on raw TCP sockets.
          Anything Web establishes encrypted peer-to-peer WebRTC DataChannels via a room code or QR link and uses the File API for streaming transfers.
        </div>
      </Card>

      {errorMsg && (
        <Card padding="10px 14px" style={{ marginBottom: 16, background: "var(--any-danger-soft)", borderColor: "transparent" }}>
          <span style={{ color: "var(--any-danger)", fontSize: 13 }}>{errorMsg}</span>
        </Card>
      )}

      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(310px, 1fr))", gap: 16 }}>
        <Card>
          <h2 style={{ margin: "0 0 12px", fontSize: 15, fontWeight: 600 }}>1. Pairing Session</h2>
          <div style={{ display: "grid", gap: 10 }}>
            <label style={{ fontSize: 12.5 }}>
              Device Name
              <input className="any-input" value={displayName} onChange={(e) => setDisplayName(e.target.value)} style={{ marginTop: 4 }} />
            </label>
            <label style={{ fontSize: 12.5 }}>
              Room / Pairing Code
              <input className="any-input any-mono" value={roomId} onChange={(e) => setRoomId(e.target.value)} style={{ marginTop: 4 }} />
            </label>
            <label style={{ fontSize: 12.5 }}>
              Signaling WebSocket URL
              <input className="any-input any-mono" value={signalingUrl} onChange={(e) => setSignalingUrl(e.target.value)} style={{ marginTop: 4 }} />
            </label>
            <details style={{ fontSize: 12 }}>
              <summary style={{ cursor: "pointer", color: "var(--any-text-secondary)" }}>
                Optional TURN Relay (for strict corporate/mobile NATs)
              </summary>
              <div style={{ display: "grid", gap: 6, marginTop: 8 }}>
                <input className="any-input any-mono" placeholder="turn:turn.example.org:3478" value={turnUrl} onChange={(e) => setTurnUrl(e.target.value)} />
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 6 }}>
                  <input className="any-input" placeholder="TURN username" value={turnUser} onChange={(e) => setTurnUser(e.target.value)} />
                  <input className="any-input" type="password" placeholder="TURN credential" value={turnCred} onChange={(e) => setTurnCred(e.target.value)} />
                </div>
              </div>
            </details>
            <div style={{ display: "flex", gap: 8, marginTop: 4, flexWrap: "wrap" }}>
              <Button variant="primary" onClick={handleConnect}>
                <Wifi size={14} /> Join Room
              </Button>
              <Button variant="secondary" onClick={() => client.disconnect()}>
                Disconnect
              </Button>
              <Button
                variant="secondary"
                onClick={async () => {
                  await navigator.clipboard?.writeText(roomShareUrl);
                  setCopiedLink(true);
                  window.setTimeout(() => setCopiedLink(false), 1800);
                }}
              >
                {copiedLink ? <Check size={14} /> : <Copy size={14} />}
                {copiedLink ? "Copied Link" : "Copy Share URL"}
              </Button>
            </div>
            <div style={{ fontSize: 12.5, color: "var(--any-text-secondary)" }}>
              Connected peers in room: <strong>{peers.length}</strong>{" "}
              {peers.map((p) => (
                <span key={p.peer_id} className="any-badge" style={{ marginLeft: 6 }}>
                  {p.display_name} ({p.platform})
                </span>
              ))}
            </div>
          </div>
        </Card>

        <div>
          <QrCodeDisplay
            qrUri={roomShareUrl}
            shortCode={roomId}
            expiresAtUnixMs={Date.now() + 900_000}
          />
          <div style={{ textAlign: "center", fontSize: 11.5, color: "var(--any-text-muted)", marginTop: 6 }}>
            <QrCode size={12} style={{ verticalAlign: "middle", marginRight: 4 }} />
            Open this link or scan from another browser / iPhone / Android device
          </div>
        </div>
      </div>

      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(310px, 1fr))", gap: 16, marginTop: 16 }}>
        <Card>
          <h2 style={{ margin: "0 0 12px", fontSize: 15, fontWeight: 600 }}>2. Send Files or Folders</h2>
          <input
            ref={fileInputRef}
            type="file"
            multiple
            style={{ display: "none" }}
            onChange={(e) => {
              if (e.target.files) setFiles((prev) => [...prev, ...Array.from(e.target.files!)]);
            }}
          />
          <input
            ref={folderInputRef}
            type="file"
            webkitdirectory=""
            multiple
            style={{ display: "none" }}
            onChange={(e) => {
              if (e.target.files) setFiles((prev) => [...prev, ...Array.from(e.target.files!)]);
            }}
          />
          <DropZone
            active={dropActive}
            onDragOver={(e) => {
              e.preventDefault();
              setDropActive(true);
            }}
            onDragLeave={() => setDropActive(false)}
            onDrop={(e) => {
              e.preventDefault();
              setDropActive(false);
              if (e.dataTransfer.files.length > 0) {
                setFiles((prev) => [...prev, ...Array.from(e.dataTransfer.files)]);
              }
            }}
            onPickFiles={() => fileInputRef.current?.click()}
            onPickFolder={() => folderInputRef.current?.click()}
          />
          <div style={{ marginTop: 12 }}>
            <FileList
              items={files.map((f) => ({ name: f.name, sizeBytes: f.size }))}
              onRemove={(idx) => setFiles((prev) => prev.filter((_, i) => i !== idx))}
            />
          </div>
          <div style={{ marginTop: 12, display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
            <div style={{ display: "flex", gap: 6, flex: 1 }}>
              <input
                className="any-input"
                placeholder="Quick text / link..."
                value={clipText}
                onChange={(e) => setClipText(e.target.value)}
              />
              <Button
                size="sm"
                variant="secondary"
                disabled={!clipText.trim()}
                onClick={() => {
                  try {
                    client.sendClipboard(clipText);
                    setClipText("");
                  } catch (e) {
                    setErrorMsg(String(e));
                  }
                }}
              >
                Push Text
              </Button>
            </div>
            <Button variant="primary" disabled={files.length === 0} onClick={handleSend}>
              <Send size={14} /> Send ({files.length})
            </Button>
          </div>
        </Card>

        <Card>
          <h2 style={{ margin: "0 0 12px", fontSize: 15, fontWeight: 600 }}>3. Receive Files & Progress</h2>
          {incomingOffer && (
            <Card padding="12px" style={{ marginBottom: 12, background: "var(--any-surface-muted)" }}>
              <div style={{ display: "flex", justifyContent: "space-between", marginBottom: 8 }}>
                <strong>Offer from {incomingOffer.senderName}</strong>
                <span className="any-badge any-badge--accent any-tabular">{formatBytes(incomingOffer.totalBytes)}</span>
              </div>
              <FileList
                items={incomingOffer.items.map((i) => ({ name: i.relativePath, sizeBytes: i.sizeBytes }))}
              />
              <div style={{ display: "flex", gap: 8, justifyContent: "flex-end", marginTop: 10 }}>
                <Button size="sm" variant="danger" onClick={() => { client.respondToOffer(false); setIncomingOffer(null); }}>
                  Reject
                </Button>
                <Button size="sm" variant="primary" onClick={() => { client.respondToOffer(true); setIncomingOffer(null); }}>
                  Accept Transfer
                </Button>
              </div>
            </Card>
          )}

          {progress && (
            <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 14 }}>
              <ProgressRing percent={pct} tone={progress.done ? "success" : "accent"} />
              <div style={{ flex: 1 }}>
                <div style={{ display: "flex", justifyContent: "space-between", fontSize: 12.5, marginBottom: 4 }}>
                  <strong>{progress.fileName}</strong>
                  <span className="any-tabular">{formatSpeed(progress.speedBps)}</span>
                </div>
                <ProgressBar percent={pct} tone={progress.done ? "success" : "accent"} />
              </div>
            </div>
          )}

          {receivedFiles.length === 0 && receivedClips.length === 0 ? (
            <div style={{ fontSize: 13, color: "var(--any-text-muted)", textAlign: "center", padding: "20px 8px" }}>
              Received files will appear here with SHA-256 verification and instant save links.
            </div>
          ) : (
            <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              {receivedFiles.map((f, idx) => (
                <div
                  key={`${f.name}-${idx}`}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    padding: "8px 10px",
                    borderRadius: 10,
                    background: "var(--any-surface-muted)",
                  }}
                >
                  <div>
                    <div style={{ fontSize: 13, fontWeight: 600 }}>{f.relativePath}</div>
                    <div style={{ fontSize: 11.5, color: "var(--any-text-muted)", display: "flex", alignItems: "center", gap: 6 }}>
                      <span className="any-tabular">{formatBytes(f.sizeBytes)}</span>
                      {f.verified && (
                        <span className="any-badge any-badge--success">
                          <ShieldCheck size={11} /> Verified
                        </span>
                      )}
                    </div>
                  </div>
                  {f.blobUrl && (
                    <a
                      href={f.blobUrl}
                      download={f.name}
                      className="any-btn any-btn--primary any-btn--sm"
                      style={{ textDecoration: "none" }}
                    >
                      <Download size={13} /> Save
                    </a>
                  )}
                </div>
              ))}
              {receivedClips.map((c, idx) => (
                <div key={idx} style={{ padding: "8px 10px", borderRadius: 10, background: "var(--any-surface-muted)", fontSize: 12.5 }}>
                  <strong>Snippet from {c.senderName}:</strong> {c.text}
                </div>
              ))}
            </div>
          )}
        </Card>
      </div>
      <footer style={{ textAlign: "center", marginTop: 22, fontSize: 12, color: "var(--any-text-muted)" }}>
        Anything v0.1.0 · Created by <strong>Yaswanth.B</strong> · Open-source WebRTC Receiver &amp; Sender
      </footer>
    </div>
  );
};
