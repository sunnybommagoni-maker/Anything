import { sanitizeRelativePath } from "@anything/shared";

const WEB_CHUNK_SIZE = 64 * 1024;
const HIGH_WATER_MARK = 2 * 1024 * 1024;

export interface WebPeerInfo {
  peer_id: string;
  display_name: string;
  platform: string;
}

export interface WebOfferItem {
  name: string;
  relativePath: string;
  sizeBytes: number;
  sha256Hex: string;
}

export interface WebIncomingOffer {
  transferId: string;
  senderName: string;
  items: WebOfferItem[];
  totalBytes: number;
}

export interface WebTransferProgress {
  transferId: string;
  fileName: string;
  bytesTransferred: number;
  totalBytes: number;
  speedBps: number;
  done: boolean;
}

export interface ReceivedWebFile {
  name: string;
  relativePath: string;
  sizeBytes: number;
  verified: boolean;
  blobUrl?: string;
}

type ControlEnvelope =
  | {
      kind: "offer";
      transferId: string;
      senderName: string;
      items: WebOfferItem[];
      totalBytes: number;
    }
  | { kind: "accept"; transferId: string }
  | { kind: "reject"; transferId: string }
  | { kind: "file_start"; transferId: string; itemIndex: number }
  | { kind: "file_end"; transferId: string; itemIndex: number }
  | { kind: "clipboard"; text: string; senderName: string };

export interface WebShareCallbacks {
  onStatus: (status: string) => void;
  onPeersChanged: (peers: WebPeerInfo[]) => void;
  onOffer: (offer: WebIncomingOffer) => void;
  onProgress: (prog: WebTransferProgress) => void;
  onFileReceived: (file: ReceivedWebFile) => void;
  onClipboard: (text: string, senderName: string) => void;
  onError: (msg: string) => void;
}

export class WebRtcShareClient {
  private ws: WebSocket | null = null;
  private pc: RTCPeerConnection | null = null;
  private dc: RTCDataChannel | null = null;
  private peerId = `web-${safeUuid().slice(0, 8)}`;
  private roomId = "";
  private displayName = "Web Browser";
  private peers: WebPeerInfo[] = [];
  private callbacks: WebShareCallbacks;
  private iceServers: RTCIceServer[] = [{ urls: "stun:stun.l.google.com:19302" }];
  private pendingAcceptResolve: ((accepted: boolean) => void) | null = null;
  private incomingOffer: WebIncomingOffer | null = null;
  private currentRecvItemIndex = 0;
  private recvChunks: Uint8Array[] = [];
  private recvBytesForItem = 0;
  private totalRecvBytes = 0;
  private recvStartMs = 0;

  constructor(callbacks: WebShareCallbacks) {
    this.callbacks = callbacks;
  }

  async connect(
    signalingUrl: string,
    roomId: string,
    displayName: string,
    iceServers?: RTCIceServer[]
  ): Promise<void> {
    this.disconnect();
    this.roomId = roomId;
    this.displayName = displayName;
    this.iceServers =
      iceServers && iceServers.length > 0
        ? iceServers
        : [{ urls: "stun:stun.l.google.com:19302" }];
    this.callbacks.onStatus("Connecting to signaling...");

    this.ws = new WebSocket(signalingUrl);
    this.ws.onopen = () => {
      this.sendSignalRaw({
        type: "join_room",
        room_id: this.roomId,
        peer_id: this.peerId,
        display_name: this.displayName,
        platform: "web",
      });
      this.callbacks.onStatus(`Connected to room ${this.roomId}`);
    };
    this.ws.onerror = () => {
      this.callbacks.onError("Signaling WebSocket connection failed.");
      this.callbacks.onStatus("Disconnected");
    };
    this.ws.onclose = () => {
      this.callbacks.onStatus("Disconnected");
    };
    this.ws.onmessage = async (ev) => {
      try {
        const msg = JSON.parse(String(ev.data));
        await this.handleSignaling(msg);
      } catch (err) {
        this.callbacks.onError(String(err));
      }
    };
  }

  disconnect(): void {
    this.pendingAcceptResolve?.(false);
    this.pendingAcceptResolve = null;
    this.dc?.close();
    this.pc?.close();
    this.ws?.close();
    this.dc = null;
    this.pc = null;
    this.ws = null;
    this.peers = [];
    this.callbacks.onPeersChanged([]);
  }

  /**
   * Serverless Direct P2P pairing (Step 1 - Sender/Initiator):
   * Generates a self-contained Offer code bundled with gathered ICE candidates
   * so two browsers can connect directly without running a signaling server.
   */
  async createManualOffer(displayName: string, iceServers?: RTCIceServer[]): Promise<string> {
    this.disconnect();
    this.displayName = displayName;
    if (iceServers && iceServers.length > 0) {
      this.iceServers = iceServers;
    }
    const pc = new RTCPeerConnection({ iceServers: this.iceServers });
    this.pc = pc;
    this.wireManualConnectionEvents(pc);
    const dc = pc.createDataChannel("anything-data", { ordered: true });
    this.attachDataChannel(dc);
    const offer = await pc.createOffer();
    await pc.setLocalDescription(offer);
    await waitForIceGathering(pc);
    this.callbacks.onStatus("Offer Ready — Share Offer Code with Receiver");
    return encodeManualBundle({ name: displayName, sdp: pc.localDescription! });
  }

  /**
   * Serverless Direct P2P pairing (Step 2 - Receiver):
   * Accepts an `ANYWEB1:` Offer code and returns a self-contained Answer code.
   */
  async acceptManualOfferAndCreateAnswer(
    offerCode: string,
    displayName: string,
    iceServers?: RTCIceServer[]
  ): Promise<string> {
    this.disconnect();
    this.displayName = displayName;
    if (iceServers && iceServers.length > 0) {
      this.iceServers = iceServers;
    }
    const decoded = decodeManualBundle(offerCode);
    const pc = new RTCPeerConnection({ iceServers: this.iceServers });
    this.pc = pc;
    this.wireManualConnectionEvents(pc);
    pc.ondatachannel = (ev) => {
      this.attachDataChannel(ev.channel);
    };
    await pc.setRemoteDescription(new RTCSessionDescription(decoded.sdp));
    const answer = await pc.createAnswer();
    await pc.setLocalDescription(answer);
    await waitForIceGathering(pc);
    this.peers = [{ peer_id: "manual-peer", display_name: decoded.name || "Remote Browser", platform: "web" }];
    this.callbacks.onPeersChanged(this.peers);
    this.callbacks.onStatus("Answer Ready — Send Answer Code Back to Starter");
    return encodeManualBundle({ name: displayName, sdp: pc.localDescription! });
  }

  /**
   * Serverless Direct P2P pairing (Step 3 - Sender/Initiator):
   * Completes the direct WebRTC DataChannel using the Receiver's `ANYWEB1:` Answer code.
   */
  async completeManualOffer(answerCode: string): Promise<void> {
    if (!this.pc) {
      throw new Error("Create an Offer code first before pasting an Answer code.");
    }
    const decoded = decodeManualBundle(answerCode);
    await this.pc.setRemoteDescription(new RTCSessionDescription(decoded.sdp));
    this.peers = [{ peer_id: "manual-peer", display_name: decoded.name || "Remote Browser", platform: "web" }];
    this.callbacks.onPeersChanged(this.peers);
  }

  private wireManualConnectionEvents(pc: RTCPeerConnection): void {
    pc.onconnectionstatechange = () => {
      this.callbacks.onStatus(`WebRTC Direct: ${pc.connectionState}`);
    };
  }

  respondToOffer(accepted: boolean): void {
    if (!this.incomingOffer || !this.dc) return;
    const tid = this.incomingOffer.transferId;
    this.sendControl({ kind: accepted ? "accept" : "reject", transferId: tid });
    if (!accepted) {
      this.incomingOffer = null;
    } else {
      this.recvStartMs = performance.now();
      this.totalRecvBytes = 0;
    }
  }

  async sendFiles(files: File[]): Promise<void> {
    if (!this.dc || this.dc.readyState !== "open") {
      throw new Error("WebRTC DataChannel is not open. Join a room with a peer first.");
    }

    const transferId = safeUuid();
    const items: WebOfferItem[] = [];
    let totalBytes = 0;

    for (const file of files) {
      const rawRel = (file as File & { webkitRelativePath?: string }).webkitRelativePath || file.name;
      const cleanRel = sanitizeRelativePath(rawRel);
      const sha256Hex = await computeFileSha256Hex(file);
      items.push({
        name: file.name,
        relativePath: cleanRel,
        sizeBytes: file.size,
        sha256Hex,
      });
      totalBytes += file.size;
    }

    const acceptedPromise = new Promise<boolean>((resolve) => {
      this.pendingAcceptResolve = resolve;
    });

    this.sendControl({
      kind: "offer",
      transferId,
      senderName: this.displayName,
      items,
      totalBytes,
    });

    const accepted = await acceptedPromise;
    if (!accepted) {
      throw new Error("Transfer was rejected by the remote browser/device.");
    }

    const startMs = performance.now();
    let sentTotal = 0;

    for (let i = 0; i < files.length; i++) {
      const file = files[i];
      this.sendControl({ kind: "file_start", transferId, itemIndex: i });
      let offset = 0;
      while (offset < file.size) {
        if (this.dc.bufferedAmount > HIGH_WATER_MARK) {
          await waitBufferedLow(this.dc);
        }
        const slice = await file.slice(offset, offset + WEB_CHUNK_SIZE).arrayBuffer();
        this.dc.send(slice);
        offset += slice.byteLength;
        sentTotal += slice.byteLength;
        const elapsed = Math.max(0.05, (performance.now() - startMs) / 1000);
        this.callbacks.onProgress({
          transferId,
          fileName: file.name,
          bytesTransferred: sentTotal,
          totalBytes,
          speedBps: sentTotal / elapsed,
          done: false,
        });
      }
      this.sendControl({ kind: "file_end", transferId, itemIndex: i });
    }

    const elapsed = Math.max(0.05, (performance.now() - startMs) / 1000);
    this.callbacks.onProgress({
      transferId,
      fileName: files[files.length - 1]?.name ?? "Transfer",
      bytesTransferred: totalBytes,
      totalBytes,
      speedBps: totalBytes / elapsed,
      done: true,
    });
  }

  sendClipboard(text: string): void {
    if (!this.dc || this.dc.readyState !== "open") {
      throw new Error("WebRTC DataChannel is not connected.");
    }
    this.sendControl({ kind: "clipboard", text, senderName: this.displayName });
  }

  private async handleSignaling(msg: Record<string, unknown>): Promise<void> {
    if (msg.type === "room_peers") {
      const existing = (msg.peers as WebPeerInfo[]) ?? [];
      this.peers = existing;
      this.callbacks.onPeersChanged(this.peers);
      if (existing.length > 0) {
        // Joiner always initiates WebRTC offer so existing room peer never causes offer glare.
        await this.startPeerConnection(true, existing[0].peer_id);
      }
    } else if (msg.type === "peer_joined") {
      const joined: WebPeerInfo = {
        peer_id: String(msg.peer_id),
        display_name: String(msg.display_name),
        platform: String(msg.platform),
      };
      this.peers = [...this.peers.filter((p) => p.peer_id !== joined.peer_id), joined];
      this.callbacks.onPeersChanged(this.peers);
    } else if (msg.type === "peer_left") {
      const leftId = String(msg.peer_id);
      this.peers = this.peers.filter((p) => p.peer_id !== leftId);
      this.callbacks.onPeersChanged(this.peers);
      if (this.peers.length === 0) {
        this.dc?.close();
        this.pc?.close();
        this.dc = null;
        this.pc = null;
      }
    } else if (msg.type === "signal") {
      const payload = msg.payload as { sdp?: RTCSessionDescriptionInit; candidate?: RTCIceCandidateInit };
      const fromPeer = String(msg.from_peer_id);
      if (!this.pc) {
        await this.startPeerConnection(false, fromPeer);
      }
      if (payload.sdp && this.pc) {
        await this.pc.setRemoteDescription(new RTCSessionDescription(payload.sdp));
        if (payload.sdp.type === "offer") {
          const answer = await this.pc.createAnswer();
          await this.pc.setLocalDescription(answer);
          this.sendSignalToPeer(fromPeer, { sdp: answer });
        }
      } else if (payload.candidate && this.pc) {
        await this.pc.addIceCandidate(new RTCIceCandidate(payload.candidate));
      }
    } else if (msg.type === "rate_limited") {
      this.callbacks.onError("Signaling rate limit reached. Wait a few seconds and retry.");
    }
  }

  private async startPeerConnection(isInitiator: boolean, targetPeerId: string): Promise<void> {
    this.pc = new RTCPeerConnection({
      iceServers: this.iceServers,
    });
    this.pc.onicecandidate = (ev) => {
      if (ev.candidate) {
        this.sendSignalToPeer(targetPeerId, { candidate: ev.candidate.toJSON() });
      }
    };
    this.pc.onconnectionstatechange = () => {
      if (this.pc) {
        this.callbacks.onStatus(`WebRTC: ${this.pc.connectionState}`);
      }
    };

    if (isInitiator) {
      const dc = this.pc.createDataChannel("anything-data", { ordered: true });
      this.attachDataChannel(dc);
      const offer = await this.pc.createOffer();
      await this.pc.setLocalDescription(offer);
      this.sendSignalToPeer(targetPeerId, { sdp: offer });
    } else {
      this.pc.ondatachannel = (ev) => {
        this.attachDataChannel(ev.channel);
      };
    }
  }

  private attachDataChannel(dc: RTCDataChannel): void {
    dc.binaryType = "arraybuffer";
    dc.bufferedAmountLowThreshold = 512 * 1024;
    this.dc = dc;
    dc.onopen = () => {
      this.callbacks.onStatus("Encrypted WebRTC P2P DataChannel Open");
    };
    dc.onmessage = async (ev) => {
      if (typeof ev.data === "string") {
        const ctrl = JSON.parse(ev.data) as ControlEnvelope;
        await this.handleControl(ctrl);
      } else if (ev.data instanceof ArrayBuffer) {
        const chunk = new Uint8Array(ev.data);
        this.recvChunks.push(chunk);
        this.recvBytesForItem += chunk.byteLength;
        this.totalRecvBytes += chunk.byteLength;
        if (this.incomingOffer) {
          const item = this.incomingOffer.items[this.currentRecvItemIndex];
          const elapsed = Math.max(0.05, (performance.now() - this.recvStartMs) / 1000);
          this.callbacks.onProgress({
            transferId: this.incomingOffer.transferId,
            fileName: item?.relativePath ?? "Incoming file",
            bytesTransferred: this.totalRecvBytes,
            totalBytes: this.incomingOffer.totalBytes,
            speedBps: this.totalRecvBytes / elapsed,
            done: false,
          });
        }
      }
    };
  }

  private async handleControl(ctrl: ControlEnvelope): Promise<void> {
    if (ctrl.kind === "offer") {
      // Validate every relative path before prompting user.
      for (const item of ctrl.items) {
        sanitizeRelativePath(item.relativePath);
      }
      this.incomingOffer = {
        transferId: ctrl.transferId,
        senderName: ctrl.senderName,
        items: ctrl.items,
        totalBytes: ctrl.totalBytes,
      };
      this.callbacks.onOffer(this.incomingOffer);
    } else if (ctrl.kind === "accept") {
      this.pendingAcceptResolve?.(true);
      this.pendingAcceptResolve = null;
    } else if (ctrl.kind === "reject") {
      this.pendingAcceptResolve?.(false);
      this.pendingAcceptResolve = null;
    } else if (ctrl.kind === "file_start") {
      this.currentRecvItemIndex = ctrl.itemIndex;
      this.recvChunks = [];
      this.recvBytesForItem = 0;
    } else if (ctrl.kind === "file_end") {
      if (!this.incomingOffer) return;
      const item = this.incomingOffer.items[ctrl.itemIndex];
      const blob = new Blob(this.recvChunks as BlobPart[]);
      const sha = await computeBlobSha256Hex(blob);
      const verified = sha === item.sha256Hex;
      const blobUrl = URL.createObjectURL(blob);
      this.callbacks.onFileReceived({
        name: item.name,
        relativePath: item.relativePath,
        sizeBytes: this.recvBytesForItem,
        verified,
        blobUrl,
      });
      this.recvChunks = [];
      if (ctrl.itemIndex + 1 >= this.incomingOffer.items.length) {
        this.callbacks.onProgress({
          transferId: this.incomingOffer.transferId,
          fileName: item.relativePath,
          bytesTransferred: this.incomingOffer.totalBytes,
          totalBytes: this.incomingOffer.totalBytes,
          speedBps: 0,
          done: true,
        });
      }
    } else if (ctrl.kind === "clipboard") {
      this.callbacks.onClipboard(ctrl.text, ctrl.senderName);
    }
  }

  private sendControl(ctrl: ControlEnvelope): void {
    this.dc?.send(JSON.stringify(ctrl));
  }

  private sendSignalRaw(obj: Record<string, unknown>): void {
    if (this.ws?.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(obj));
    }
  }

  private sendSignalToPeer(targetPeerId: string, payload: unknown): void {
    this.sendSignalRaw({
      type: "signal",
      room_id: this.roomId,
      from_peer_id: this.peerId,
      to_peer_id: targetPeerId,
      payload,
    });
  }
}

async function waitBufferedLow(dc: RTCDataChannel): Promise<void> {
  await new Promise<void>((resolve) => {
    const handler = () => {
      dc.removeEventListener("bufferedamountlow", handler);
      resolve();
    };
    dc.addEventListener("bufferedamountlow", handler);
  });
}

async function computeFileSha256Hex(file: File): Promise<string> {
  const buf = await file.arrayBuffer();
  return bufferSha256Hex(buf);
}

async function computeBlobSha256Hex(blob: Blob): Promise<string> {
  const buf = await blob.arrayBuffer();
  return bufferSha256Hex(buf);
}

function safeUuid(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  const bytes = new Uint8Array(16);
  if (typeof crypto !== "undefined" && typeof crypto.getRandomValues === "function") {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i++) {
      bytes[i] = Math.floor(Math.random() * 256);
    }
  }
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

async function bufferSha256Hex(buf: ArrayBuffer): Promise<string> {
  if (!crypto?.subtle) return "";
  const digest = await crypto.subtle.digest("SHA-256", buf);
  return Array.from(new Uint8Array(digest))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

function encodeManualBundle(bundle: { name: string; sdp: RTCSessionDescriptionInit }): string {
  const bytes = new TextEncoder().encode(JSON.stringify(bundle));
  let binary = "";
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  const b64 = btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  return `ANYWEB1:${b64}`;
}

function decodeManualBundle(raw: string): { name: string; sdp: RTCSessionDescriptionInit } {
  const trimmed = raw.trim();
  const payload = trimmed.startsWith("ANYWEB1:") ? trimmed.slice("ANYWEB1:".length) : trimmed;
  const b64 = payload.replace(/-/g, "+").replace(/_/g, "/");
  const padded = b64 + "=".repeat((4 - (b64.length % 4)) % 4);
  const binary = atob(padded);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return JSON.parse(new TextDecoder().decode(bytes)) as {
    name: string;
    sdp: RTCSessionDescriptionInit;
  };
}

async function waitForIceGathering(pc: RTCPeerConnection, timeoutMs = 2500): Promise<void> {
  if (pc.iceGatheringState === "complete") return;
  await new Promise<void>((resolve) => {
    const finish = () => {
      pc.removeEventListener("icegatheringstatechange", onChange);
      window.clearTimeout(timer);
      resolve();
    };
    const onChange = () => {
      if (pc.iceGatheringState === "complete") finish();
    };
    const timer = window.setTimeout(finish, timeoutMs);
    pc.addEventListener("icegatheringstatechange", onChange);
  });
}
