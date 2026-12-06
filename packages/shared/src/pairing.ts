import type { PairingPayload, Platform } from "./types";

const KNOWN_PLATFORMS = new Set<Platform>([
  "windows",
  "android",
  "linux",
  "macos",
  "ios",
  "web",
  "unknown",
]);

export function normalizeShortCode(raw: string): string {
  const cleaned = raw.replace(/[^a-zA-Z0-9]/g, "").toUpperCase();
  const body = cleaned.startsWith("ANY") ? cleaned.slice(3) : cleaned;
  if (body.length === 8) {
    return `ANY-${body.slice(0, 4)}-${body.slice(4)}`;
  }
  return cleaned;
}

export function renderPairingUri(payload: PairingPayload): string {
  const params = new URLSearchParams();
  params.set("v", String(payload.protocol_version));
  params.set("id", payload.device_id);
  params.set("name", payload.display_name);
  params.set("plat", payload.platform);
  params.set("fp", payload.fingerprint_hex);
  params.set("addrs", payload.addrs.join(","));
  if (payload.relay_url) {
    params.set("relay", payload.relay_url);
  }
  params.set("tid", payload.token_id);
  params.set("sec", payload.pairing_secret_b64);
  params.set("code", payload.short_code);
  params.set("exp", String(payload.expires_at_unix_ms));
  return `anything://pair?${params.toString()}`;
}

export function parsePairingUri(rawUri: string): PairingPayload {
  const trimmed = rawUri.trim();
  if (!trimmed.startsWith("anything://pair?")) {
    throw new Error("Expected anything://pair?... URI");
  }
  const query = trimmed.slice("anything://pair?".length);
  const params = new URLSearchParams(query);

  const version = Number(params.get("v") ?? "1");
  if (version !== 1) {
    throw new Error(`Unsupported protocol version ${version}`);
  }
  const device_id = params.get("id");
  const fingerprint_hex = params.get("fp");
  const token_id = params.get("tid");
  const pairing_secret_b64 = params.get("sec");
  const expRaw = params.get("exp");

  if (!device_id || !fingerprint_hex || !token_id || !pairing_secret_b64 || !expRaw) {
    throw new Error("Pairing URI is missing required fields");
  }

  const platRaw = (params.get("plat") ?? "unknown").toLowerCase() as Platform;
  const platform: Platform = KNOWN_PLATFORMS.has(platRaw) ? platRaw : "unknown";
  const addrs = (params.get("addrs") ?? "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
  const relay_url = params.get("relay")?.trim() || null;

  if (addrs.length === 0 && !relay_url) {
    throw new Error("Pairing URI has no reachable address or relay URL");
  }

  return {
    protocol_version: 1,
    device_id,
    display_name: params.get("name") ?? "Anything Device",
    platform,
    fingerprint_hex,
    addrs,
    relay_url,
    token_id,
    pairing_secret_b64,
    short_code: normalizeShortCode(params.get("code") ?? ""),
    expires_at_unix_ms: Number(expRaw),
  };
}
